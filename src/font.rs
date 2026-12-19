/// Minimal crisp 5x7 ASCII pixel-art bitmap font (0x20..=0x7E)
/// and bounds-checked indexed framebuffer drawing primitives.

const FONT_W: usize = 5;
const FONT_H: usize = 7;

// Each glyph is 7 rows; the lowest 5 bits represent pixels from left (bit 4) to right (bit 0).
const GLYPHS: [[u8; 7]; 95] = [
    [0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00], // ' '
    [0x04, 0x04, 0x04, 0x04, 0x04, 0x00, 0x04], // '!'
    [0x0A, 0x0A, 0x00, 0x00, 0x00, 0x00, 0x00], // '"'
    [0x0A, 0x0A, 0x1F, 0x0A, 0x1F, 0x0A, 0x0A], // '#'
    [0x04, 0x0F, 0x14, 0x0E, 0x05, 0x1E, 0x04], // '$'
    [0x18, 0x19, 0x02, 0x04, 0x08, 0x13, 0x03], // '%'
    [0x0C, 0x12, 0x14, 0x08, 0x15, 0x12, 0x0D], // '&'
    [0x06, 0x04, 0x08, 0x00, 0x00, 0x00, 0x00], // '''
    [0x02, 0x04, 0x08, 0x08, 0x08, 0x04, 0x02], // '('
    [0x08, 0x04, 0x02, 0x02, 0x02, 0x04, 0x08], // ')'
    [0x00, 0x04, 0x15, 0x0E, 0x15, 0x04, 0x00], // '*'
    [0x00, 0x04, 0x04, 0x1F, 0x04, 0x04, 0x00], // '+'
    [0x00, 0x00, 0x00, 0x00, 0x06, 0x04, 0x08], // ','
    [0x00, 0x00, 0x00, 0x1F, 0x00, 0x00, 0x00], // '-'
    [0x00, 0x00, 0x00, 0x00, 0x00, 0x0C, 0x0C], // '.'
    [0x00, 0x01, 0x02, 0x04, 0x08, 0x10, 0x00], // '/'
    [0x0E, 0x11, 0x13, 0x15, 0x19, 0x11, 0x0E], // '0'
    [0x04, 0x0C, 0x04, 0x04, 0x04, 0x04, 0x0E], // '1'
    [0x0E, 0x11, 0x01, 0x02, 0x04, 0x08, 0x1F], // '2'
    [0x1F, 0x02, 0x04, 0x02, 0x01, 0x11, 0x0E], // '3'
    [0x02, 0x06, 0x0A, 0x12, 0x1F, 0x02, 0x02], // '4'
    [0x1F, 0x10, 0x1E, 0x01, 0x01, 0x11, 0x0E], // '5'
    [0x06, 0x08, 0x10, 0x1E, 0x11, 0x11, 0x0E], // '6'
    [0x1F, 0x01, 0x02, 0x04, 0x08, 0x08, 0x08], // '7'
    [0x0E, 0x11, 0x11, 0x0E, 0x11, 0x11, 0x0E], // '8'
    [0x0E, 0x11, 0x11, 0x0F, 0x01, 0x02, 0x0C], // '9'
    [0x00, 0x0C, 0x0C, 0x00, 0x0C, 0x0C, 0x00], // ':'
    [0x00, 0x0C, 0x0C, 0x00, 0x0C, 0x04, 0x08], // ';'
    [0x02, 0x04, 0x08, 0x10, 0x08, 0x04, 0x02], // '<'
    [0x00, 0x00, 0x1F, 0x00, 0x1F, 0x00, 0x00], // '='
    [0x08, 0x04, 0x02, 0x01, 0x02, 0x04, 0x08], // '>'
    [0x0E, 0x11, 0x01, 0x02, 0x04, 0x00, 0x04], // '?'
    [0x0E, 0x11, 0x01, 0x0D, 0x15, 0x15, 0x0E], // '@'
    [0x0E, 0x11, 0x11, 0x11, 0x1F, 0x11, 0x11], // 'A'
    [0x1E, 0x11, 0x11, 0x1E, 0x11, 0x11, 0x1E], // 'B'
    [0x0E, 0x11, 0x10, 0x10, 0x10, 0x11, 0x0E], // 'C'
    [0x1C, 0x12, 0x11, 0x11, 0x11, 0x12, 0x1C], // 'D'
    [0x1F, 0x10, 0x10, 0x1E, 0x10, 0x10, 0x1F], // 'E'
    [0x1F, 0x10, 0x10, 0x1E, 0x10, 0x10, 0x10], // 'F'
    [0x0E, 0x11, 0x10, 0x17, 0x11, 0x11, 0x0F], // 'G'
    [0x11, 0x11, 0x11, 0x1F, 0x11, 0x11, 0x11], // 'H'
    [0x0E, 0x04, 0x04, 0x04, 0x04, 0x04, 0x0E], // 'I'
    [0x07, 0x02, 0x02, 0x02, 0x02, 0x12, 0x0C], // 'J'
    [0x11, 0x12, 0x14, 0x18, 0x14, 0x12, 0x11], // 'K'
    [0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x1F], // 'L'
    [0x11, 0x1B, 0x15, 0x15, 0x11, 0x11, 0x11], // 'M'
    [0x11, 0x11, 0x19, 0x15, 0x13, 0x11, 0x11], // 'N'
    [0x0E, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0E], // 'O'
    [0x1E, 0x11, 0x11, 0x1E, 0x10, 0x10, 0x10], // 'P'
    [0x0E, 0x11, 0x11, 0x11, 0x15, 0x12, 0x0D], // 'Q'
    [0x1E, 0x11, 0x11, 0x1E, 0x14, 0x12, 0x11], // 'R'
    [0x0F, 0x10, 0x10, 0x0E, 0x01, 0x01, 0x1E], // 'S'
    [0x1F, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04], // 'T'
    [0x11, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0E], // 'U'
    [0x11, 0x11, 0x11, 0x11, 0x11, 0x0A, 0x04], // 'V'
    [0x11, 0x11, 0x11, 0x15, 0x15, 0x15, 0x0A], // 'W'
    [0x11, 0x11, 0x0A, 0x04, 0x0A, 0x11, 0x11], // 'X'
    [0x11, 0x11, 0x11, 0x0A, 0x04, 0x04, 0x04], // 'Y'
    [0x1F, 0x01, 0x02, 0x04, 0x08, 0x10, 0x1F], // 'Z'
    [0x0E, 0x08, 0x08, 0x08, 0x08, 0x08, 0x0E], // '['
    [0x00, 0x10, 0x08, 0x04, 0x02, 0x01, 0x00], // '\'
    [0x0E, 0x02, 0x02, 0x02, 0x02, 0x02, 0x0E], // ']'
    [0x04, 0x0A, 0x11, 0x00, 0x00, 0x00, 0x00], // '^'
    [0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x1F], // '_'
    [0x08, 0x04, 0x02, 0x00, 0x00, 0x00, 0x00], // '`'
    [0x00, 0x00, 0x0E, 0x01, 0x0F, 0x11, 0x0F], // 'a'
    [0x10, 0x10, 0x16, 0x19, 0x11, 0x11, 0x1E], // 'b'
    [0x00, 0x00, 0x0E, 0x10, 0x10, 0x11, 0x0E], // 'c'
    [0x01, 0x01, 0x0D, 0x13, 0x11, 0x11, 0x0F], // 'd'
    [0x00, 0x00, 0x0E, 0x11, 0x1F, 0x10, 0x0E], // 'e'
    [0x06, 0x09, 0x08, 0x1C, 0x08, 0x08, 0x08], // 'f'
    [0x00, 0x0F, 0x11, 0x11, 0x0F, 0x01, 0x0E], // 'g'
    [0x10, 0x10, 0x16, 0x19, 0x11, 0x11, 0x11], // 'h'
    [0x04, 0x00, 0x0C, 0x04, 0x04, 0x04, 0x0E], // 'i'
    [0x02, 0x00, 0x06, 0x02, 0x02, 0x12, 0x0C], // 'j'
    [0x10, 0x10, 0x12, 0x14, 0x18, 0x14, 0x12], // 'k'
    [0x0C, 0x04, 0x04, 0x04, 0x04, 0x04, 0x0E], // 'l'
    [0x00, 0x00, 0x1A, 0x15, 0x15, 0x11, 0x11], // 'm'
    [0x00, 0x00, 0x16, 0x19, 0x11, 0x11, 0x11], // 'n'
    [0x00, 0x00, 0x0E, 0x11, 0x11, 0x11, 0x0E], // 'o'
    [0x00, 0x00, 0x1E, 0x11, 0x1E, 0x10, 0x10], // 'p'
    [0x00, 0x00, 0x0D, 0x13, 0x0F, 0x01, 0x01], // 'q'
    [0x00, 0x00, 0x16, 0x19, 0x10, 0x10, 0x10], // 'r'
    [0x00, 0x00, 0x0E, 0x10, 0x0E, 0x01, 0x1E], // 's'
    [0x08, 0x08, 0x1C, 0x08, 0x08, 0x09, 0x06], // 't'
    [0x00, 0x00, 0x11, 0x11, 0x11, 0x13, 0x0D], // 'u'
    [0x00, 0x00, 0x11, 0x11, 0x11, 0x0A, 0x04], // 'v'
    [0x00, 0x00, 0x11, 0x11, 0x15, 0x15, 0x0A], // 'w'
    [0x00, 0x00, 0x11, 0x0A, 0x04, 0x0A, 0x11], // 'x'
    [0x00, 0x00, 0x11, 0x11, 0x0F, 0x01, 0x0E], // 'y'
    [0x00, 0x00, 0x1F, 0x02, 0x04, 0x08, 0x1F], // 'z'
    [0x02, 0x04, 0x04, 0x08, 0x04, 0x04, 0x02], // '{'
    [0x04, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04], // '|'
    [0x08, 0x04, 0x04, 0x02, 0x04, 0x04, 0x08], // '}'
    [0x00, 0x00, 0x08, 0x15, 0x02, 0x00, 0x00], // '~'
];

pub struct Canvas<'a> {
    pub buf: &'a mut [u8],
    pub width: usize,
    pub height: usize,
    pub stride: usize,
}

impl<'a> Canvas<'a> {
    #[inline]
    pub fn put_pixel(&mut self, x: i32, y: i32, color: u8) {
        if x >= 0 && y >= 0 && (x as usize) < self.width && (y as usize) < self.height {
            self.buf[y as usize * self.stride + x as usize] = color;
        }
    }

    pub fn fill_rect(&mut self, x: i32, y: i32, w: i32, h: i32, color: u8) {
        let x0 = x.max(0) as usize;
        let y0 = y.max(0) as usize;
        let x1 = (x + w).min(self.width as i32).max(0) as usize;
        let y1 = (y + h).min(self.height as i32).max(0) as usize;
        if x0 >= x1 || y0 >= y1 {
            return;
        }
        for row in y0..y1 {
            let start = row * self.stride + x0;
            let end = row * self.stride + x1;
            self.buf[start..end].fill(color);
        }
    }

    pub fn draw_rect_border(&mut self, x: i32, y: i32, w: i32, h: i32, color: u8) {
        if w <= 0 || h <= 0 {
            return;
        }
        self.fill_rect(x, y, w, 1, color);
        self.fill_rect(x, y + h - 1, w, 1, color);
        self.fill_rect(x, y, 1, h, color);
        self.fill_rect(x + w - 1, y, 1, h, color);
    }

    pub fn draw_hline(&mut self, x: i32, y: i32, w: i32, color: u8) {
        self.fill_rect(x, y, w, 1, color);
    }

    pub fn draw_char(&mut self, x: i32, y: i32, ch: char, color: u8, scale: i32) {
        let code = ch as u32;
        let idx = if (0x20..=0x7E).contains(&code) {
            (code - 0x20) as usize
        } else {
            (b'?' - 0x20) as usize
        };
        let glyph = GLYPHS[idx];
        let s = scale.max(1);
        for (ry, &bits) in glyph.iter().enumerate() {
            for rx in 0..FONT_W {
                if (bits & (1 << (4 - rx))) != 0 {
                    self.fill_rect(x + rx as i32 * s, y + ry as i32 * s, s, s, color);
                }
            }
        }
    }

    pub fn measure_text(text: &str, scale: i32) -> i32 {
        if text.is_empty() {
            return 0;
        }
        if text.is_ascii() {
            let len = text.chars().count() as i32;
            let s = scale.max(1);
            return len * ((FONT_W as i32 + 1) * s) - s;
        }
        measure_text_gdi(text, scale)
    }

    pub fn truncate_to_width(text: &str, max_px: i32, scale: i32) -> String {
        if text.is_ascii() {
            let s = scale.max(1);
            let cell = (FONT_W as i32 + 1) * s;
            let max_chars = ((max_px + s) / cell).max(0) as usize;
            let chars: Vec<char> = text.chars().collect();
            if chars.len() <= max_chars {
                return text.to_string();
            }
            if max_chars <= 3 {
                return chars.into_iter().take(max_chars).collect();
            }
            let mut out: String = chars.into_iter().take(max_chars - 3).collect();
            out.push_str("...");
            return out;
        }
        if max_px <= 0 {
            return String::new();
        }
        if measure_text_gdi(text, scale) <= max_px {
            return text.to_string();
        }
        let chars: Vec<char> = text.chars().collect();
        let mut lo = 0usize;
        let mut hi = chars.len();
        let mut best = 0usize;
        while lo <= hi {
            let mid = (lo + hi) / 2;
            let mut candidate: String = chars.iter().take(mid).collect();
            candidate.push_str("...");
            if measure_text_gdi(&candidate, scale) <= max_px {
                best = mid;
                lo = mid + 1;
            } else if mid == 0 {
                break;
            } else {
                hi = mid - 1;
            }
        }
        let total = chars.len();
        let mut out: String = chars.into_iter().take(best).collect();
        if best < total {
            out.push_str("...");
        }
        out
    }

    pub fn draw_text(&mut self, x: i32, y: i32, text: &str, color: u8, scale: i32) {
        if text.is_empty() {
            return;
        }
        if text.is_ascii() {
            let s = scale.max(1);
            let step = (FONT_W as i32 + 1) * s;
            let mut cx = x;
            for ch in text.chars() {
                self.draw_char(cx, y, ch, color, s);
                cx += step;
            }
            return;
        }
        self.draw_text_gdi(x, y, text, color, scale);
    }

    /// Renders any Unicode script (Cyrillic, Greek, accented Latin, CJK, symbols, etc.)
    /// via pure-CPU Win32 GDI onto a tiny temporary DIB, stamping lit pixels onto the
    /// 8-bit indexed framebuffer using reserved UI palette index `color`.
    #[cfg(windows)]
    fn draw_text_gdi(&mut self, x: i32, y: i32, text: &str, color: u8, scale: i32) {
        use windows::Win32::Foundation::{COLORREF, SIZE};
        use windows::Win32::Graphics::Gdi::{
            BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CLIP_DEFAULT_PRECIS, CreateCompatibleDC,
            CreateDIBSection, CreateFontW, DEFAULT_CHARSET, DEFAULT_PITCH, DIB_RGB_COLORS,
            DeleteDC, DeleteObject, FW_SEMIBOLD, FF_DONTCARE, GdiFlush, GetTextExtentPoint32W,
            HGDIOBJ, NONANTIALIASED_QUALITY, OUT_DEFAULT_PRECIS, SelectObject, SetBkColor,
            SetBkMode, SetTextColor, TextOutW, TRANSPARENT,
        };
        use windows::core::w;

        let wide: Vec<u16> = text.encode_utf16().collect();
        if wide.is_empty() {
            return;
        }
        let target_h = (font_height(scale) + 2).max(10);

        unsafe {
            let hdc = CreateCompatibleDC(None);
            if hdc.0.is_null() {
                return;
            }
            let hfont = CreateFontW(
                -target_h,
                0,
                0,
                0,
                FW_SEMIBOLD.0 as i32,
                0,
                0,
                0,
                DEFAULT_CHARSET,
                OUT_DEFAULT_PRECIS,
                CLIP_DEFAULT_PRECIS,
                NONANTIALIASED_QUALITY,
                (DEFAULT_PITCH.0 | FF_DONTCARE.0) as u32,
                w!("Segoe UI"),
            );
            let old_font = if !hfont.0.is_null() {
                SelectObject(hdc, HGDIOBJ(hfont.0))
            } else {
                HGDIOBJ::default()
            };

            let mut sz = SIZE::default();
            let _ = GetTextExtentPoint32W(hdc, &wide, &mut sz);
            let w_px = sz.cx.clamp(1, self.width as i32);
            let h_px = sz.cy.max(target_h).clamp(1, self.height as i32);

            let bmi = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: w_px,
                    biHeight: -h_px, // top-down
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };

            let mut bits: *mut core::ffi::c_void = std::ptr::null_mut();
            if let Ok(hbmp) = CreateDIBSection(Some(hdc), &bmi, DIB_RGB_COLORS, &mut bits, None, 0)
                && !hbmp.0.is_null()
                && !bits.is_null()
            {
                let old_bmp = SelectObject(hdc, HGDIOBJ(hbmp.0));
                let _ = SetBkColor(hdc, COLORREF(0x000000));
                let _ = SetBkMode(hdc, TRANSPARENT);
                let _ = SetTextColor(hdc, COLORREF(0xFFFFFF));

                let len = (w_px * h_px) as usize;
                std::ptr::write_bytes(bits as *mut u32, 0, len);
                let _ = TextOutW(hdc, 0, 0, &wide);
                let _ = GdiFlush();

                let slice = std::slice::from_raw_parts(bits as *const u32, len);
                let y_off = y - ((h_px - font_height(scale)) / 2).max(0);
                for row in 0..h_px {
                    let row_idx = (row * w_px) as usize;
                    for col in 0..w_px {
                        if (slice[row_idx + col as usize] & 0x00FFFFFF) > 0x404040 {
                            self.put_pixel(x + col, y_off + row, color);
                        }
                    }
                }

                let _ = SelectObject(hdc, old_bmp);
                let _ = DeleteObject(HGDIOBJ(hbmp.0));
            }

            if !hfont.0.is_null() {
                let _ = SelectObject(hdc, old_font);
                let _ = DeleteObject(HGDIOBJ(hfont.0));
            }
            let _ = DeleteDC(hdc);
        }
    }

    #[cfg(not(windows))]
    fn draw_text_gdi(&mut self, x: i32, y: i32, text: &str, color: u8, scale: i32) {
        let s = scale.max(1);
        let step = (FONT_W as i32 + 1) * s;
        let mut cx = x;
        for ch in text.chars() {
            self.draw_char(cx, y, map_unicode_fallback(ch), color, s);
            cx += step;
        }
    }

    pub fn draw_text_right(&mut self, right_x: i32, y: i32, text: &str, color: u8, scale: i32) {
        let w = Self::measure_text(text, scale);
        self.draw_text(right_x - w, y, text, color, scale);
    }

    pub fn draw_play_icon(&mut self, x: i32, y: i32, size: i32, color: u8) {
        let half = size / 2;
        for row in 0..size {
            let dist = (row - half).abs();
            let bar_w = (size - dist * 2).max(1);
            self.fill_rect(x, y + row, bar_w, 1, color);
        }
    }

    pub fn draw_pause_icon(&mut self, x: i32, y: i32, size: i32, color: u8) {
        let bar_w = (size / 3).max(2);
        let gap = (size - bar_w * 2).max(2);
        self.fill_rect(x, y, bar_w, size, color);
        self.fill_rect(x + bar_w + gap, y, bar_w, size, color);
    }

    pub fn draw_stop_icon(&mut self, x: i32, y: i32, size: i32, color: u8) {
        self.fill_rect(x, y, size, size, color);
    }

    pub fn draw_indexed_art(&mut self, x: i32, y: i32, w: usize, h: usize, pixels: &[u8]) {
        if pixels.len() < w * h {
            return;
        }
        for row in 0..h {
            let dy = y + row as i32;
            if dy < 0 || dy as usize >= self.height {
                continue;
            }
            for col in 0..w {
                let dx = x + col as i32;
                if dx >= 0 && (dx as usize) < self.width {
                    self.buf[dy as usize * self.stride + dx as usize] = pixels[row * w + col];
                }
            }
        }
    }

    pub fn draw_dot(&mut self, cx: i32, cy: i32, r: i32, color: u8) {
        let r2 = r * r;
        for dy in -r..=r {
            for dx in -r..=r {
                if dx * dx + dy * dy <= r2 {
                    self.put_pixel(cx + dx, cy + dy, color);
                }
            }
        }
    }
}

pub const fn font_height(scale: i32) -> i32 {
    FONT_H as i32 * if scale < 1 { 1 } else { scale }
}

#[cfg(windows)]
fn measure_text_gdi(text: &str, scale: i32) -> i32 {
    use windows::Win32::Foundation::SIZE;
    use windows::Win32::Graphics::Gdi::{
        CLIP_DEFAULT_PRECIS, CreateCompatibleDC, CreateFontW, DEFAULT_CHARSET, DEFAULT_PITCH,
        DeleteDC, DeleteObject, FF_DONTCARE, FW_SEMIBOLD, GetTextExtentPoint32W, HGDIOBJ,
        NONANTIALIASED_QUALITY, OUT_DEFAULT_PRECIS, SelectObject,
    };
    use windows::core::w;

    let wide: Vec<u16> = text.encode_utf16().collect();
    if wide.is_empty() {
        return 0;
    }
    let target_h = (font_height(scale) + 2).max(10);
    unsafe {
        let hdc = CreateCompatibleDC(None);
        if hdc.0.is_null() {
            return (text.chars().count() as i32) * (FONT_W as i32 + 1) * scale.max(1);
        }
        let hfont = CreateFontW(
            -target_h,
            0,
            0,
            0,
            FW_SEMIBOLD.0 as i32,
            0,
            0,
            0,
            DEFAULT_CHARSET,
            OUT_DEFAULT_PRECIS,
            CLIP_DEFAULT_PRECIS,
            NONANTIALIASED_QUALITY,
            (DEFAULT_PITCH.0 | FF_DONTCARE.0) as u32,
            w!("Segoe UI"),
        );
        let old_font = if !hfont.0.is_null() {
            SelectObject(hdc, HGDIOBJ(hfont.0))
        } else {
            HGDIOBJ::default()
        };
        let mut sz = SIZE::default();
        let _ = GetTextExtentPoint32W(hdc, &wide, &mut sz);
        if !hfont.0.is_null() {
            let _ = SelectObject(hdc, old_font);
            let _ = DeleteObject(HGDIOBJ(hfont.0));
        }
        let _ = DeleteDC(hdc);
        sz.cx.max(0)
    }
}

#[cfg(not(windows))]
fn measure_text_gdi(text: &str, scale: i32) -> i32 {
    if text.is_empty() {
        return 0;
    }
    let len = text.chars().count() as i32;
    let s = scale.max(1);
    len * ((FONT_W as i32 + 1) * s) - s
}

#[cfg(not(windows))]
fn map_unicode_fallback(ch: char) -> char {
    match ch {
        '\u{2018}' | '\u{2019}' | '\u{2032}' => '\'',
        '\u{201C}' | '\u{201D}' | '\u{2033}' => '"',
        '\u{2010}'..='\u{2015}' | '\u{2212}' => '-',
        '\u{2022}' | '\u{00B7}' => '.',
        '\u{00D7}' => 'x',
        '\u{00A0}' => ' ',
        '\u{00C0}'..='\u{00C5}' => 'A',
        '\u{00C7}' => 'C',
        '\u{00C8}'..='\u{00CB}' => 'E',
        '\u{00CC}'..='\u{00CF}' => 'I',
        '\u{00D1}' => 'N',
        '\u{00D2}'..='\u{00D6}' | '\u{00D8}' => 'O',
        '\u{00D9}'..='\u{00DC}' => 'U',
        '\u{00DD}' => 'Y',
        '\u{00E0}'..='\u{00E5}' => 'a',
        '\u{00E7}' => 'c',
        '\u{00E8}'..='\u{00EB}' => 'e',
        '\u{00EC}'..='\u{00EF}' => 'i',
        '\u{00F1}' => 'n',
        '\u{00F2}'..='\u{00F6}' | '\u{00F8}' => 'o',
        '\u{00F9}'..='\u{00FC}' => 'u',
        '\u{00FD}' | '\u{00FF}' => 'y',
        c if c.is_ascii() => c,
        _ => '?',
    }
}
