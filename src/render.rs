//! Platform-independent pure-CPU 8-bit indexed scene compositor and pane renderer.
//! Shared between the Windows GDI backend (`wallpaper.rs`) and the Linux Wayland
//! `wl_shm` backend (`wayland.rs`).

use crate::config::AppConfig;
use crate::font::{Canvas, font_height};
use crate::media::{ART_SIZE, MediaSnapshot, PlayState};
use crate::palette::{PaletteEngine, build_background, idx};
use crate::ticker::{TickerSnapshot, local_secs_since_midnight};

pub fn effective_tod_secs(config: &AppConfig) -> f32 {
    config
        .time_override_secs
        .map(|s| s as f32)
        .unwrap_or_else(local_secs_since_midnight)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DirtyRect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl DirtyRect {
    pub const EMPTY: Self = Self {
        x: 0,
        y: 0,
        w: 0,
        h: 0,
    };

    pub fn is_empty(self) -> bool {
        self.w <= 0 || self.h <= 0
    }
}

/// Tiny saved background patch (~35-40 KB per pane) so repositioning/hiding panes
/// leaves zero ghost trails without duplicating the full framebuffer.
pub struct SavedPatch {
    x: usize,
    y: usize,
    w: usize,
    h: usize,
    pixels: Vec<u8>,
}

impl SavedPatch {
    pub fn capture(
        buf: &[u8],
        fb_w: usize,
        fb_h: usize,
        stride: usize,
        r: DirtyRect,
    ) -> Option<Self> {
        let x0 = r.x.max(0) as usize;
        let y0 = r.y.max(0) as usize;
        let x1 = (r.x + r.w).min(fb_w as i32).max(0) as usize;
        let y1 = (r.y + r.h).min(fb_h as i32).max(0) as usize;
        if x0 >= x1 || y0 >= y1 {
            return None;
        }
        let w = x1 - x0;
        let h = y1 - y0;
        let mut pixels = Vec::with_capacity(w * h);
        for row in y0..y1 {
            let start = row * stride + x0;
            pixels.extend_from_slice(&buf[start..start + w]);
        }
        Some(Self {
            x: x0,
            y: y0,
            w,
            h,
            pixels,
        })
    }

    pub fn restore(&self, buf: &mut [u8], stride: usize) -> DirtyRect {
        for row in 0..self.h {
            let dst_start = (self.y + row) * stride + self.x;
            let src_start = row * self.w;
            buf[dst_start..dst_start + self.w]
                .copy_from_slice(&self.pixels[src_start..src_start + self.w]);
        }
        DirtyRect {
            x: self.x as i32,
            y: self.y as i32,
            w: self.w as i32,
            h: self.h as i32,
        }
    }
}

pub fn effective_scale(configured: i32, display_height: usize) -> i32 {
    if (1..=3).contains(&configured) {
        configured
    } else if display_height >= 1600 {
        3
    } else {
        2
    }
}

pub fn place_pane(
    x_pct: f32,
    y_pct: f32,
    pane_w: i32,
    pane_h: i32,
    screen_w: i32,
    screen_h: i32,
    windowed: bool,
) -> DirtyRect {
    let margin = if windowed { 18 } else { 28 };
    let taskbar_pad = if windowed { 18 } else { 72 };
    let max_x = (screen_w - pane_w - margin * 2).max(0);
    let max_y = (screen_h - pane_h - margin - taskbar_pad).max(0);
    let x = (margin + (x_pct.clamp(0.0, 1.0) * max_x as f32).round() as i32)
        .clamp(0, (screen_w - pane_w).max(0));
    let y = (margin + (y_pct.clamp(0.0, 1.0) * max_y as f32).round() as i32)
        .clamp(0, (screen_h - pane_h).max(0));
    DirtyRect {
        x,
        y,
        w: pane_w.min(screen_w).max(0),
        h: pane_h.min(screen_h).max(0),
    }
}

pub fn compute_ticker_rect(config: &AppConfig, width: usize, height: usize, windowed: bool) -> DirtyRect {
    let s = effective_scale(config.ticker_scale, height);
    let w = (156 * s).min(width as i32 - 8).max(160);
    let row_h = font_height(s) + 7 * s;
    let h = (15 * s) + 4 * row_h + 6 * s;
    place_pane(
        config.ticker_x_pct,
        config.ticker_y_pct,
        w,
        h,
        width as i32,
        height as i32,
        windowed,
    )
}

pub fn compute_media_rect(config: &AppConfig, width: usize, height: usize, windowed: bool) -> DirtyRect {
    let s = effective_scale(config.media_scale, height);
    let art_px = if config.show_album_art {
        ART_SIZE as i32
    } else {
        0
    };
    let pad = 6 * s;
    let w = if config.show_album_art {
        (196 * s).min(width as i32 - 8).max(200)
    } else {
        (156 * s).min(width as i32 - 8).max(160)
    };
    let text_h = font_height((s - 1).max(1)) * 2 + font_height(s) + 13 * s;
    let h = art_px.max(text_h) + pad * 2;
    place_pane(
        config.media_x_pct,
        config.media_y_pct,
        w,
        h,
        width as i32,
        height as i32,
        windowed,
    )
}

pub fn draw_placeholder_vinyl(c: &mut Canvas<'_>, x: i32, y: i32, size: i32) {
    c.fill_rect(x, y, size, size, idx::ART_BASE);
    for dy in 0..size {
        for dx in 0..size {
            let rx = dx - size / 2;
            let ry = dy - size / 2;
            let d = ((rx * rx + ry * ry) as f32).sqrt();
            let shade = if d < 4.0 {
                idx::ART_BASE + 7
            } else if d < 10.0 {
                idx::ACCENT_AMBER
            } else if d < 26.0 {
                idx::ART_BASE + 1 + ((d as i32) % 3) as u8
            } else if d < 28.0 {
                idx::ART_BASE + 4
            } else {
                idx::ART_BASE
            };
            c.put_pixel(x + dx, y + dy, shade);
        }
    }
}

pub fn format_price(price: f64) -> String {
    if price >= 10_000.0 {
        format!("{:.0}", price)
    } else if price >= 100.0 {
        format!("{:.2}", price)
    } else {
        format!("{:.4}", price)
    }
}

/// Draw the market ticker pane onto `canvas` at `r`.
pub fn draw_ticker_pane(
    canvas: &mut Canvas<'_>,
    r: DirtyRect,
    config: &AppConfig,
    display_height: usize,
    snap: &TickerSnapshot,
) {
    if r.is_empty() {
        return;
    }
    let s = effective_scale(config.ticker_scale, display_height);
    let hs = (s - 1).max(1);
    let pad = 6 * s;
    let header_h = 13 * s;

    canvas.fill_rect(r.x, r.y, r.w, r.h, idx::PANEL_BG);
    canvas.fill_rect(r.x, r.y, r.w, header_h, idx::PANEL_HEADER_BG);
    canvas.draw_rect_border(r.x, r.y, r.w, r.h, idx::PANEL_BORDER);
    canvas.draw_hline(r.x, r.y + header_h, r.w, idx::PANEL_BORDER);

    let header_text_y = r.y + (header_h - font_height(hs)) / 2;
    canvas.draw_text(r.x + pad, header_text_y, "TICKER", idx::TEXT_PRIMARY, hs);

    let badge_color = if snap.is_live {
        idx::ACCENT_GREEN
    } else {
        idx::ACCENT_AMBER
    };
    let status_label = format!("{} {}", snap.status, snap.updated_hhmm);
    let dot_r = (hs + 1).min(3);
    let status_w = Canvas::measure_text(&status_label, hs);
    let dot_x = r.x + r.w - pad - status_w - dot_r * 3;
    let dot_y = r.y + header_h / 2;
    let pulse_ms = snap
        .updated_at
        .map(|t| t.elapsed().as_millis())
        .unwrap_or(u128::MAX);
    if pulse_ms < 250 {
        canvas.draw_dot(dot_x, dot_y, dot_r + 2, badge_color);
        canvas.draw_dot(dot_x, dot_y, dot_r, idx::TEXT_PRIMARY);
    } else if pulse_ms < 550 {
        canvas.draw_dot(dot_x, dot_y, dot_r + 1, badge_color);
    } else if pulse_ms < 850 {
        canvas.draw_dot(dot_x, dot_y, dot_r, idx::TEXT_PRIMARY);
        canvas.draw_dot(dot_x, dot_y, (dot_r - 1).max(1), badge_color);
    } else {
        canvas.draw_dot(dot_x, dot_y, dot_r, badge_color);
    }
    canvas.draw_text_right(r.x + r.w - pad, header_text_y, &status_label, badge_color, hs);

    let row_h = font_height(s) + 7 * s;
    let mut cy = r.y + header_h + 4 * s;
    for (i, q) in snap.quotes.iter().take(4).enumerate() {
        if cy + row_h > r.y + r.h {
            break;
        }
        if i > 0 {
            canvas.draw_hline(r.x + pad, cy - 2 * s, r.w - pad * 2, idx::PANEL_BORDER);
        }
        let text_y = cy + (row_h - font_height(s)) / 2;
        canvas.draw_text(r.x + pad, text_y, &q.symbol, idx::TEXT_PRIMARY, s);

        let chg_color = if q.change_pct >= 0.0 {
            idx::ACCENT_GREEN
        } else {
            idx::ACCENT_RED
        };
        let chg_str = format!("{:+.2}%", q.change_pct);
        let chg_w = Canvas::measure_text(&chg_str, hs);
        let chg_y = cy + (row_h - font_height(hs)) / 2;
        canvas.draw_text_right(r.x + r.w - pad, chg_y, &chg_str, chg_color, hs);

        let price_str = format_price(q.price);
        canvas.draw_text_right(
            r.x + r.w - pad - chg_w - 6 * s,
            text_y,
            &price_str,
            idx::TEXT_PRIMARY,
            s,
        );
        cy += row_h;
    }
}

/// Draw the media / now-playing pane onto `canvas` at `r`.
pub fn draw_media_pane(
    canvas: &mut Canvas<'_>,
    r: DirtyRect,
    config: &AppConfig,
    display_height: usize,
    snap: &MediaSnapshot,
) {
    if r.is_empty() {
        return;
    }
    let s = effective_scale(config.media_scale, display_height);
    let hs = (s - 1).max(1);
    let pad = 6 * s;
    let art_px = ART_SIZE as i32;

    canvas.fill_rect(r.x, r.y, r.w, r.h, idx::PANEL_BG);
    canvas.draw_rect_border(r.x, r.y, r.w, r.h, idx::PANEL_BORDER);

    let tx = if config.show_album_art {
        let art_x = r.x + pad;
        let art_y = r.y + (r.h - art_px) / 2;
        if let Some(ref art) = snap.art {
            canvas.draw_indexed_art(art_x, art_y, ART_SIZE, ART_SIZE, art);
        } else {
            draw_placeholder_vinyl(canvas, art_x, art_y, art_px);
        }
        canvas.draw_rect_border(art_x - 1, art_y - 1, art_px + 2, art_px + 2, idx::PANEL_BORDER);
        art_x + art_px + 7 * s
    } else {
        r.x + pad
    };

    let max_w = (r.x + r.w - pad - tx).max(20);
    let icon_size = font_height(hs).max(7);

    let (state_label, state_color) = match snap.state {
        PlayState::Playing => ("NOW PLAYING", idx::ACCENT_GREEN),
        PlayState::Paused => ("PAUSED", idx::ACCENT_AMBER),
        PlayState::Stopped => ("STOPPED", idx::TEXT_MUTED),
        PlayState::Idle => ("MEDIA IDLE", idx::TEXT_MUTED),
    };

    let total_text_h = font_height(hs) + 6 * s + font_height(s) + 5 * s + font_height(hs);
    let row1_y = r.y + ((r.h - total_text_h) / 2).max(pad);
    match snap.state {
        PlayState::Playing => canvas.draw_play_icon(tx, row1_y, icon_size, state_color),
        PlayState::Paused => canvas.draw_pause_icon(tx, row1_y, icon_size, state_color),
        PlayState::Stopped | PlayState::Idle => {
            canvas.draw_stop_icon(tx + 1, row1_y + 1, (icon_size - 2).max(4), state_color)
        }
    }
    canvas.draw_text(tx + icon_size + 5, row1_y, state_label, state_color, hs);

    let row2_y = row1_y + font_height(hs) + 6 * s;
    let title_trunc = Canvas::truncate_to_width(&snap.title, max_w, s);
    canvas.draw_text(tx, row2_y, &title_trunc, idx::TEXT_PRIMARY, s);

    let row3_y = row2_y + font_height(s) + 5 * s;
    let artist_trunc = Canvas::truncate_to_width(&snap.artist, max_w, hs);
    canvas.draw_text(tx, row3_y, &artist_trunc, idx::TEXT_MUTED, hs);
}

/// Platform-agnostic 8-bit indexed scene state with saved-patch dirty-rect relayout.
pub struct SceneState {
    pub width: usize,
    pub height: usize,
    pub stride: usize,
    pub framebuffer: Vec<u8>,
    pub palette: PaletteEngine,
    pub ticker_rect: DirtyRect,
    pub media_rect: DirtyRect,
    saved_ticker: Option<SavedPatch>,
    saved_media: Option<SavedPatch>,
}

impl SceneState {
    pub fn new(
        width: usize,
        height: usize,
        config: &AppConfig,
        windowed: bool,
        ticker: &TickerSnapshot,
        media: &MediaSnapshot,
    ) -> (Self, Option<String>) {
        let width = width.max(320);
        let height = height.max(240);
        let stride = (width + 3) & !3;
        let (framebuffer, custom_pal, warning) = build_background(
            config.scene,
            config.custom_bg_path.as_deref(),
            width,
            height,
            stride,
        );
        let palette = PaletteEngine::new(
            config.scene,
            custom_pal,
            config.time_of_day,
            effective_tod_secs(config),
        );
        let mut state = Self {
            width,
            height,
            stride,
            framebuffer,
            palette,
            ticker_rect: DirtyRect::EMPTY,
            media_rect: DirtyRect::EMPTY,
            saved_ticker: None,
            saved_media: None,
        };
        state.redraw_all_panes(config, windowed, ticker, media);
        (state, warning)
    }

    pub fn restore_patches(&mut self) -> (Option<DirtyRect>, Option<DirtyRect>) {
        // Restore in reverse draw order so overlapping panes restore cleanly.
        let r_m = self
            .saved_media
            .take()
            .map(|p| p.restore(&mut self.framebuffer, self.stride));
        let r_t = self
            .saved_ticker
            .take()
            .map(|p| p.restore(&mut self.framebuffer, self.stride));
        (r_t, r_m)
    }

    pub fn redraw_all_panes(
        &mut self,
        config: &AppConfig,
        windowed: bool,
        ticker: &TickerSnapshot,
        media: &MediaSnapshot,
    ) {
        let _ = self.relayout_panes(config, windowed, ticker, media);
    }

    /// Restores previous panes, recomputes layout, redraws active panes, and returns
    /// every dirty rectangle that needs to be presented to the display surface.
    pub fn relayout_panes(
        &mut self,
        config: &AppConfig,
        windowed: bool,
        ticker: &TickerSnapshot,
        media: &MediaSnapshot,
    ) -> Vec<DirtyRect> {
        let (old_t, old_m) = self.restore_patches();
        self.ticker_rect = compute_ticker_rect(config, self.width, self.height, windowed);
        self.media_rect = compute_media_rect(config, self.width, self.height, windowed);

        if config.show_ticker {
            self.saved_ticker = SavedPatch::capture(
                &self.framebuffer,
                self.width,
                self.height,
                self.stride,
                self.ticker_rect,
            );
            let mut canvas = Canvas {
                buf: &mut self.framebuffer,
                width: self.width,
                height: self.height,
                stride: self.stride,
            };
            draw_ticker_pane(&mut canvas, self.ticker_rect, config, self.height, ticker);
        }
        if config.show_media {
            self.saved_media = SavedPatch::capture(
                &self.framebuffer,
                self.width,
                self.height,
                self.stride,
                self.media_rect,
            );
            let mut canvas = Canvas {
                buf: &mut self.framebuffer,
                width: self.width,
                height: self.height,
                stride: self.stride,
            };
            draw_media_pane(&mut canvas, self.media_rect, config, self.height, media);
        }

        let mut dirty = Vec::with_capacity(4);
        if let Some(r) = old_t {
            dirty.push(r);
        }
        if let Some(r) = old_m {
            dirty.push(r);
        }
        if config.show_ticker && !self.ticker_rect.is_empty() {
            dirty.push(self.ticker_rect);
        }
        if config.show_media && !self.media_rect.is_empty() {
            dirty.push(self.media_rect);
        }
        dirty
    }

    pub fn rebuild_background(
        &mut self,
        config: &AppConfig,
        windowed: bool,
        ticker: &TickerSnapshot,
        media: &MediaSnapshot,
    ) -> Option<String> {
        self.saved_ticker = None;
        self.saved_media = None;
        let (fb, custom_pal, warning) = build_background(
            config.scene,
            config.custom_bg_path.as_deref(),
            self.width,
            self.height,
            self.stride,
        );
        self.framebuffer = fb;
        self.palette = PaletteEngine::new(
            config.scene,
            custom_pal,
            config.time_of_day,
            effective_tod_secs(config),
        );
        self.redraw_all_panes(config, windowed, ticker, media);
        warning
    }

    pub fn resize(
        &mut self,
        new_w: usize,
        new_h: usize,
        config: &AppConfig,
        windowed: bool,
        ticker: &TickerSnapshot,
        media: &MediaSnapshot,
    ) -> Option<String> {
        self.width = new_w.max(320);
        self.height = new_h.max(240);
        self.stride = (self.width + 3) & !3;
        self.rebuild_background(config, windowed, ticker, media)
    }

    pub fn tick_palette(&mut self, config: &AppConfig) {
        let dt = 1.0 / config.fps.clamp(4, 15) as f32;
        self.palette.tick(
            dt,
            config.cycle_speed,
            config.blend_shift,
            config.time_of_day,
            effective_tod_secs(config),
        );
    }

    pub fn refresh_tod_now(&mut self, config: &AppConfig) {
        self.palette.refresh_tod_now(
            config.blend_shift,
            config.time_of_day,
            effective_tod_secs(config),
        );
    }

    /// Converts the entire 8-bit indexed framebuffer into a packed XRGB8888 (`u32`) buffer.
    #[allow(dead_code)]
    pub fn render_xrgb8888(&self, dst: &mut [u32], dst_stride_px: usize) {
        let mut lut = [0u32; 256];
        for (i, c) in self.palette.colors.iter().enumerate() {
            lut[i] = c.to_xrgb8888();
        }
        let w = self.width.min(dst_stride_px);
        for y in 0..self.height {
            let src_row = &self.framebuffer[y * self.stride..y * self.stride + w];
            let dst_start = y * dst_stride_px;
            if dst_start + w > dst.len() {
                break;
            }
            let dst_row = &mut dst[dst_start..dst_start + w];
            for (out, &idx_px) in dst_row.iter_mut().zip(src_row.iter()) {
                *out = lut[idx_px as usize];
            }
        }
    }

    /// Converts a dirty rectangle from the 8-bit indexed framebuffer into a packed XRGB8888 buffer.
    #[allow(dead_code)]
    pub fn render_xrgb8888_rect(&self, dst: &mut [u32], dst_stride_px: usize, rect: DirtyRect) {
        let x0 = rect.x.max(0) as usize;
        let y0 = rect.y.max(0) as usize;
        let x1 = (rect.x + rect.w).min(self.width as i32).min(dst_stride_px as i32).max(0) as usize;
        let y1 = (rect.y + rect.h).min(self.height as i32).max(0) as usize;
        if x0 >= x1 || y0 >= y1 {
            return;
        }
        let mut lut = [0u32; 256];
        for (i, c) in self.palette.colors.iter().enumerate() {
            lut[i] = c.to_xrgb8888();
        }
        for y in y0..y1 {
            let src_row = &self.framebuffer[y * self.stride + x0..y * self.stride + x1];
            let dst_start = y * dst_stride_px + x0;
            let len = x1 - x0;
            if dst_start + len > dst.len() {
                break;
            }
            let dst_row = &mut dst[dst_start..dst_start + len];
            for (out, &idx_px) in dst_row.iter_mut().zip(src_row.iter()) {
                *out = lut[idx_px as usize];
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn place_pane_always_stays_inside_screen() {
        let r = place_pane(1.0, 1.0, 320, 120, 640, 480, false);
        assert!(r.x >= 0 && r.y >= 0);
        assert!(r.x + r.w <= 640 && r.y + r.h <= 480);

        let tiny = place_pane(0.5, 0.5, 500, 400, 320, 240, false);
        assert_eq!(tiny.x, 0);
        assert_eq!(tiny.y, 0);
        assert!(tiny.w <= 320 && tiny.h <= 240);
    }

    #[test]
    fn saved_patch_overlap_restores_exact_background() {
        let (w, h, stride) = (64usize, 48usize, 64usize);
        let original: Vec<u8> = (0..(stride * h)).map(|i| (i % 200) as u8).collect();
        let mut buf = original.clone();

        let r_t = DirtyRect {
            x: 10,
            y: 10,
            w: 20,
            h: 16,
        };
        let r_m = DirtyRect {
            x: 20,
            y: 14,
            w: 22,
            h: 18,
        };

        let p_t = SavedPatch::capture(&buf, w, h, stride, r_t).unwrap();
        buf.iter_mut().enumerate().for_each(|(i, px)| {
            let (x, y) = (i % stride, i / stride);
            if x >= 10 && x < 30 && y >= 10 && y < 26 {
                *px = 240;
            }
        });
        let p_m = SavedPatch::capture(&buf, w, h, stride, r_m).unwrap();
        buf.iter_mut().enumerate().for_each(|(i, px)| {
            let (x, y) = (i % stride, i / stride);
            if x >= 20 && x < 42 && y >= 14 && y < 32 {
                *px = 245;
            }
        });

        p_m.restore(&mut buf, stride);
        p_t.restore(&mut buf, stride);
        assert_eq!(buf, original);
    }

    #[test]
    fn render_xrgb8888_matches_palette_and_rect() {
        let cfg = AppConfig::default();
        let ticker = TickerSnapshot::default();
        let media = MediaSnapshot::default();
        let (scene, _) = SceneState::new(320, 240, &cfg, true, &ticker, &media);

        let mut full = vec![0u32; 320 * 240];
        scene.render_xrgb8888(&mut full, 320);

        let px = scene.framebuffer[0] as usize;
        assert_eq!(full[0], scene.palette.colors[px].to_xrgb8888());

        let mut partial = vec![0xDEAD_BEEFu32; 320 * 240];
        let rect = DirtyRect {
            x: 10,
            y: 12,
            w: 24,
            h: 18,
        };
        scene.render_xrgb8888_rect(&mut partial, 320, rect);
        assert_eq!(partial[0], 0xDEAD_BEEF);
        assert_eq!(partial[12 * 320 + 10], full[12 * 320 + 10]);
        assert_eq!(partial[29 * 320 + 33], full[29 * 320 + 33]);
    }
}
