use std::path::Path;
use std::sync::atomic::{AtomicIsize, Ordering};
use std::sync::{Arc, Mutex};

use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, CreateFontIndirectW, CreatePen, CreateSolidBrush, DeleteObject, DrawTextW,
    EndPaint, FillRect, FrameRect, GetStockObject, HBRUSH, HFONT, HGDIOBJ, InvalidateRect,
    LOGFONTW, PAINTSTRUCT, PS_SOLID, SelectObject, SetBkMode, SetTextColor, TRANSPARENT,
    DEFAULT_GUI_FONT, DT_CENTER, DT_SINGLELINE, DT_VCENTER,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::Dialogs::{
    GetOpenFileNameW, OFN_FILEMUSTEXIST, OFN_NOCHANGEDIR, OFN_PATHMUSTEXIST, OPENFILENAMEW,
};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::{EnableWindow, ReleaseCapture, SetCapture};
use windows::Win32::UI::WindowsAndMessaging::{
    BM_GETCHECK, BM_SETCHECK, BS_AUTOCHECKBOX, BS_GROUPBOX, BS_PUSHBUTTON, CB_ADDSTRING,
    CB_GETCURSEL, CB_RESETCONTENT, CB_SETCURSEL, CBN_SELCHANGE, CBS_DROPDOWNLIST, CreateWindowExW,
    DefWindowProcW,
    DestroyWindow, ES_AUTOHSCROLL, ES_NUMBER, GWLP_USERDATA, GetClientRect,
    GetWindowLongPtrW, GetWindowTextLengthW, GetWindowTextW, HMENU, IDYES, MB_ICONQUESTION,
    MB_YESNO, MessageBoxW, PostMessageW, RegisterClassW, SPI_GETNONCLIENTMETRICS, SW_RESTORE,
    SW_SHOW, SendMessageW, SetForegroundWindow, SetWindowLongPtrW, SetWindowTextW, ShowWindow,
    SystemParametersInfoW, WM_CAPTURECHANGED, WM_CLOSE, WM_COMMAND, WM_ERASEBKGND, WM_LBUTTONDOWN,
    WM_LBUTTONUP, WM_MOUSEMOVE, WM_NCDESTROY, WM_PAINT, WM_SETFONT, WM_TIMER, WNDCLASSW, WS_BORDER,
    WS_CAPTION, WS_CHILD, WS_EX_CLIENTEDGE, WS_MINIMIZEBOX, WS_OVERLAPPED, WS_SYSMENU, WS_TABSTOP,
    WS_VISIBLE, NONCLIENTMETRICSW, KillTimer, SetTimer,
};
use windows::core::{HSTRING, PCWSTR, w};

use crate::config::{AppConfig, Corner, ScenePreset, parse_symbols, sanitize_url};
use crate::palette::day_phase_label;
use crate::render::effective_tod_secs;

// Bitmask flags delivered via `WM_APP_CONFIG_CHANGED` to wallpaper window.
pub const FLAG_REBUILD_BG: usize = 1 << 0;
pub const FLAG_REFRESH_TIMER: usize = 1 << 1;
pub const FLAG_LAYOUT: usize = 1 << 2;
pub const FLAG_TICKER: usize = 1 << 3;
pub const FLAG_MONITOR: usize = 1 << 4;
pub const FLAG_EXIT_APP: usize = 1 << 5;

const FPS_OPTIONS: [u32; 6] = [4, 6, 8, 10, 12, 15];
const SPEED_OPTIONS: [f32; 6] = [0.5, 0.75, 1.0, 1.5, 2.0, 3.0];
const TOD_PRESETS: [(Option<u32>, &str); 11] = [
    (None, "Live (System Time)"),
    (Some(0), "00:00  Midnight"),
    (Some(3 * 3600), "03:00  Late Night"),
    (Some(4 * 3600 + 45 * 60), "04:45  Pre-Dawn"),
    (Some(6 * 3600 + 15 * 60), "06:15  Dawn"),
    (Some(9 * 3600), "09:00  Morning"),
    (Some(13 * 3600), "13:00  Noon"),
    (Some(16 * 3600), "16:00  Afternoon"),
    (Some(18 * 3600 + 15 * 60), "18:15  Sunset"),
    (Some(20 * 3600 + 15 * 60), "20:15  Dusk"),
    (Some(22 * 3600), "22:00  Night"),
];
const TIMER_TOD_CLOCK_ID: usize = 1;
const BUILTIN_PRESETS: [ScenePreset; 4] = [
    ScenePreset::DuskLake,
    ScenePreset::AuroraFjord,
    ScenePreset::SunsetMesa,
    ScenePreset::RainyNeon,
];

fn is_supported_scene_file(path: &Path) -> bool {
    let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
        return false;
    };
    matches!(
        ext.to_ascii_lowercase().as_str(),
        "json" | "png" | "jpg" | "jpeg" | "bmp" | "webp" | "gif"
    )
}

fn image_display_label(path: &str) -> String {
    let stem = Path::new(path)
        .file_stem()
        .and_then(|n| n.to_str())
        .unwrap_or(path);
    stem.replace(['-', '_'], " ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn collect_scene_images(cfg: &AppConfig) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut push_unique = |p: String| {
        let trimmed = p.trim();
        if !trimmed.is_empty()
            && !out.iter().any(|e| e.eq_ignore_ascii_case(trimmed))
        {
            out.push(trimmed.to_string());
        }
    };

    for p in &cfg.custom_images {
        push_unique(p.clone());
    }
    if let Some(ref p) = cfg.custom_bg_path {
        push_unique(p.clone());
    }

    // Auto-discover bundled/local scenes, preferring `images_worlds/` (full timelines) over `images/`.
    let mut dirs = Vec::new();
    let mut push_root_dirs = |root: &Path| {
        let worlds = root.join("images_worlds");
        let legacy = root.join("images");
        if worlds.is_dir() {
            if !dirs.contains(&worlds) {
                dirs.push(worlds);
            }
        } else if legacy.is_dir() && !dirs.contains(&legacy) {
            dirs.push(legacy);
        }
    };
    if let Ok(cwd) = std::env::current_dir() {
        push_root_dirs(&cwd);
    }
    if let Ok(exe) = std::env::current_exe()
        && let Some(parent) = exe.parent()
    {
        push_root_dirs(parent);
    }
    for dir in dirs {
        if let Ok(entries) = std::fs::read_dir(dir) {
            let mut found: Vec<String> = entries
                .filter_map(|e| e.ok())
                .map(|e| e.path())
                .filter(|p| p.is_file() && is_supported_scene_file(p))
                .filter_map(|p| p.to_str().map(|s| s.to_string()))
                .collect();
            found.sort_by_key(|a| a.to_ascii_lowercase());
            for p in found {
                push_unique(p);
            }
        }
    }
    out
}

// Control IDs
const ID_SCENE_COMBO: isize = 101;
const ID_BROWSE_BTN: isize = 102;
const ID_CLEAR_IMG_BTN: isize = 103;
const ID_IMG_LABEL: isize = 104;
const ID_FPS_COMBO: isize = 105;
const ID_SPEED_COMBO: isize = 106;
const ID_MONITOR_COMBO: isize = 107;
const ID_PAUSE_CHECK: isize = 108;
const ID_BLEND_CHECK: isize = 109;
const ID_TOD_CHECK: isize = 110;
const ID_TOD_COMBO: isize = 111;
const ID_TOD_LABEL: isize = 112;

const ID_SHOW_TICKER: isize = 201;
const ID_TICKER_SCALE: isize = 202;
const ID_T_TL: isize = 203;
const ID_T_TR: isize = 204;
const ID_T_BL: isize = 205;
const ID_T_BR: isize = 206;

const ID_SHOW_MEDIA: isize = 211;
const ID_MEDIA_SCALE: isize = 212;
const ID_SHOW_ART: isize = 213;
const ID_M_TL: isize = 214;
const ID_M_TR: isize = 215;
const ID_M_BL: isize = 216;
const ID_M_BR: isize = 217;
const ID_RESET_LAYOUT: isize = 218;

const ID_TICKER_URL: isize = 301;
const ID_TICKER_SYMBOLS: isize = 302;
const ID_TICKER_INTERVAL: isize = 303;
const ID_APPLY_TICKER: isize = 304;

const ID_STATUS_LABEL: isize = 401;
const ID_RESET_ALL: isize = 402;
const ID_SAVE_BTN: isize = 403;
const ID_CLOSE_BTN: isize = 404;
const ID_EXIT_BTN: isize = 405;

const BN_CLICKED_CODE: u32 = 0;

static SETTINGS_HWND: AtomicIsize = AtomicIsize::new(0);

#[derive(Clone, Copy, PartialEq, Eq)]
enum DragTarget {
    None,
    Ticker,
    Media,
}

struct PreviewState {
    settings_hwnd: HWND,
    dragging: DragTarget,
    ticker_x_pct: f32,
    ticker_y_pct: f32,
    media_x_pct: f32,
    media_y_pct: f32,
    show_ticker: bool,
    show_media: bool,
    scene: ScenePreset,
    drag_offset_x: i32,
    drag_offset_y: i32,
}

impl PreviewState {
    fn from_config(settings_hwnd: HWND, cfg: &AppConfig) -> Self {
        Self {
            settings_hwnd,
            dragging: DragTarget::None,
            ticker_x_pct: cfg.ticker_x_pct,
            ticker_y_pct: cfg.ticker_y_pct,
            media_x_pct: cfg.media_x_pct,
            media_y_pct: cfg.media_y_pct,
            show_ticker: cfg.show_ticker,
            show_media: cfg.show_media,
            scene: cfg.scene,
            drag_offset_x: 0,
            drag_offset_y: 0,
        }
    }

    fn pane_rects(&self, cw: i32, ch: i32) -> (RECT, RECT) {
        let pad_x = (cw / 40).max(4);
        let pad_top = (ch / 30).max(4);
        let taskbar_h = (ch / 14).max(10);

        let tw = (cw / 5).max(48);
        let th = (ch / 5).max(28);
        let mw = (cw / 4).max(56);
        let mh = (ch / 6).max(24);

        let max_tx = (cw - tw - pad_x * 2).max(0);
        let max_ty = (ch - th - pad_top - taskbar_h).max(0);
        let tx = pad_x + (self.ticker_x_pct.clamp(0.0, 1.0) * max_tx as f32).round() as i32;
        let ty = pad_top + (self.ticker_y_pct.clamp(0.0, 1.0) * max_ty as f32).round() as i32;

        let max_mx = (cw - mw - pad_x * 2).max(0);
        let max_my = (ch - mh - pad_top - taskbar_h).max(0);
        let mx = pad_x + (self.media_x_pct.clamp(0.0, 1.0) * max_mx as f32).round() as i32;
        let my = pad_top + (self.media_y_pct.clamp(0.0, 1.0) * max_my as f32).round() as i32;

        (
            RECT {
                left: tx,
                top: ty,
                right: tx + tw,
                bottom: ty + th,
            },
            RECT {
                left: mx,
                top: my,
                right: mx + mw,
                bottom: my + mh,
            },
        )
    }
}

struct SettingsState {
    wallpaper_hwnd: HWND,
    config_msg: u32,
    shared_config: Arc<Mutex<AppConfig>>,
    draft: AppConfig,
    monitor_labels: Vec<String>,
    scene_image_paths: Vec<String>,
    ui_font: Option<HFONT>,
    preview_hwnd: HWND,
    hwnd: HWND,
}

impl SettingsState {
    fn commit(&self, flags: usize) {
        if let Ok(mut guard) = self.shared_config.lock() {
            *guard = self.draft.clone();
        }
        unsafe {
            let _ = PostMessageW(
                Some(self.wallpaper_hwnd),
                self.config_msg,
                WPARAM(flags),
                LPARAM(0),
            );
        }
    }

    fn sync_preview(&self) {
        if self.preview_hwnd.0.is_null() {
            return;
        }
        unsafe {
            let ptr = GetWindowLongPtrW(self.preview_hwnd, GWLP_USERDATA) as *mut PreviewState;
            if !ptr.is_null() {
                let ps = &mut *ptr;
                ps.ticker_x_pct = self.draft.ticker_x_pct;
                ps.ticker_y_pct = self.draft.ticker_y_pct;
                ps.media_x_pct = self.draft.media_x_pct;
                ps.media_y_pct = self.draft.media_y_pct;
                ps.show_ticker = self.draft.show_ticker;
                ps.show_media = self.draft.show_media;
                ps.scene = self.draft.scene;
            }
            let _ = InvalidateRect(Some(self.preview_hwnd), None, false);
        }
    }

    fn set_status(&self, msg: &str) {
        set_child_text(self.hwnd, ID_STATUS_LABEL, msg);
    }

    fn refresh_tod_label(&self) {
        let label = if !self.draft.time_of_day {
            "Off (base colors)".to_string()
        } else {
            let secs = effective_tod_secs(&self.draft);
            let total = secs as u32 % 86_400;
            let hh = total / 3600;
            let mm = (total / 60) % 60;
            let phase = day_phase_label(secs);
            if self.draft.time_override_secs.is_some() {
                format!("{hh:02}:{mm:02} · {phase}*")
            } else {
                format!("{hh:02}:{mm:02} · {phase}")
            }
        };
        set_child_text(self.hwnd, ID_TOD_LABEL, &label);
    }

    fn leading_builtins(&self) -> &[ScenePreset] {
        if self.scene_image_paths.is_empty() {
            &BUILTIN_PRESETS
        } else {
            &[]
        }
    }

    fn rebuild_scene_combo(&mut self) {
        self.scene_image_paths = collect_scene_images(&self.draft);
        send_child_msg(self.hwnd, ID_SCENE_COMBO, CB_RESETCONTENT, WPARAM(0), LPARAM(0));
        for &preset in self.leading_builtins() {
            let name = HSTRING::from(preset.display_name());
            send_child_msg(
                self.hwnd,
                ID_SCENE_COMBO,
                CB_ADDSTRING,
                WPARAM(0),
                LPARAM(name.as_ptr() as isize),
            );
        }
        for path in &self.scene_image_paths {
            let label = HSTRING::from(image_display_label(path));
            send_child_msg(
                self.hwnd,
                ID_SCENE_COMBO,
                CB_ADDSTRING,
                WPARAM(0),
                LPARAM(label.as_ptr() as isize),
            );
        }
        let browse = HSTRING::from("Custom Image...");
        send_child_msg(
            self.hwnd,
            ID_SCENE_COMBO,
            CB_ADDSTRING,
            WPARAM(0),
            LPARAM(browse.as_ptr() as isize),
        );
    }

    fn selected_scene_combo_index(&self) -> usize {
        let builtins = self.leading_builtins();
        if self.draft.scene == ScenePreset::CustomImage {
            if let Some(ref cur) = self.draft.custom_bg_path
                && let Some(pos) = self
                    .scene_image_paths
                    .iter()
                    .position(|p| p.eq_ignore_ascii_case(cur))
            {
                return builtins.len() + pos;
            }
            return builtins.len() + self.scene_image_paths.len();
        }
        builtins
            .iter()
            .position(|&p| p == self.draft.scene)
            .unwrap_or(0)
    }

    fn refresh_controls_from_draft(&self) {
        unsafe {
            send_child_msg(
                self.hwnd,
                ID_SCENE_COMBO,
                CB_SETCURSEL,
                WPARAM(self.selected_scene_combo_index()),
                LPARAM(0),
            );
            let img_label = match self.draft.custom_bg_path.as_deref() {
                Some(p) if !p.is_empty() => {
                    let name = Path::new(p)
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or(p);
                    format!("Image: {name}")
                }
                _ => "Image: (none selected)".to_string(),
            };
            set_child_text(self.hwnd, ID_IMG_LABEL, &img_label);

            let fps_idx = FPS_OPTIONS
                .iter()
                .position(|&f| f == self.draft.fps)
                .unwrap_or(3);
            send_child_msg(self.hwnd, ID_FPS_COMBO, CB_SETCURSEL, WPARAM(fps_idx), LPARAM(0));

            let spd_idx = SPEED_OPTIONS
                .iter()
                .enumerate()
                .min_by(|a, b| {
                    (a.1 - self.draft.cycle_speed)
                        .abs()
                        .total_cmp(&(b.1 - self.draft.cycle_speed).abs())
                })
                .map(|(i, _)| i)
                .unwrap_or(2);
            send_child_msg(self.hwnd, ID_SPEED_COMBO, CB_SETCURSEL, WPARAM(spd_idx), LPARAM(0));

            let mon_idx = self
                .draft
                .monitor_index
                .min(self.monitor_labels.len().saturating_sub(1));
            send_child_msg(self.hwnd, ID_MONITOR_COMBO, CB_SETCURSEL, WPARAM(mon_idx), LPARAM(0));

            set_checkbox(self.hwnd, ID_PAUSE_CHECK, self.draft.paused);
            set_checkbox(self.hwnd, ID_BLEND_CHECK, self.draft.blend_shift);
            set_checkbox(self.hwnd, ID_TOD_CHECK, self.draft.time_of_day);
            let tod_idx = match self.draft.time_override_secs {
                None => 0,
                Some(secs) => TOD_PRESETS
                    .iter()
                    .enumerate()
                    .skip(1)
                    .min_by_key(|(_, (opt, _))| opt.unwrap_or(0).abs_diff(secs))
                    .map(|(i, _)| i)
                    .unwrap_or(0),
            };
            send_child_msg(self.hwnd, ID_TOD_COMBO, CB_SETCURSEL, WPARAM(tod_idx), LPARAM(0));
            if let Some(cb) = get_child(self.hwnd, ID_TOD_COMBO) {
                let _ = EnableWindow(cb, self.draft.time_of_day);
            }
            self.refresh_tod_label();
            set_checkbox(self.hwnd, ID_SHOW_TICKER, self.draft.show_ticker);
            set_checkbox(self.hwnd, ID_SHOW_MEDIA, self.draft.show_media);
            set_checkbox(self.hwnd, ID_SHOW_ART, self.draft.show_album_art);

            send_child_msg(
                self.hwnd,
                ID_TICKER_SCALE,
                CB_SETCURSEL,
                WPARAM(self.draft.ticker_scale.clamp(0, 3) as usize),
                LPARAM(0),
            );
            send_child_msg(
                self.hwnd,
                ID_MEDIA_SCALE,
                CB_SETCURSEL,
                WPARAM(self.draft.media_scale.clamp(0, 3) as usize),
                LPARAM(0),
            );

            set_child_text(self.hwnd, ID_TICKER_URL, &self.draft.ticker_url);
            set_child_text(
                self.hwnd,
                ID_TICKER_SYMBOLS,
                &self.draft.ticker_symbols.join(","),
            );
            set_child_text(
                self.hwnd,
                ID_TICKER_INTERVAL,
                &self.draft.ticker_interval_secs.to_string(),
            );

            // Enable/disable Clear button depending on whether a custom image is selected
            if let Some(btn) = get_child(self.hwnd, ID_CLEAR_IMG_BTN) {
                let _ = EnableWindow(btn, self.draft.custom_bg_path.is_some());
            }
        }
        self.sync_preview();
    }

    fn pull_ticker_fields(&mut self) -> Result<Option<String>, String> {
        let raw_url = get_child_text(self.hwnd, ID_TICKER_URL);
        let trimmed_url = raw_url.trim();
        if !trimmed_url.is_empty() {
            let clean = sanitize_url(trimmed_url);
            if clean.is_empty() {
                return Err("URL must start with http:// or https://".into());
            }
            self.draft.ticker_url = clean;
        } else {
            self.draft.ticker_url.clear();
        }

        let raw_syms = get_child_text(self.hwnd, ID_TICKER_SYMBOLS);
        self.draft.ticker_symbols = parse_symbols(&raw_syms);

        let raw_int = get_child_text(self.hwnd, ID_TICKER_INTERVAL);
        let cleaned_int = raw_int.trim().trim_end_matches(['s', 'S']).trim();
        let (secs, note) = match cleaned_int.parse::<u64>() {
            Ok(v) if v < 10 => (10, Some("Interval min is 10s (clamped to 10s).".to_string())),
            Ok(v) if v > 300 => (300, Some("Interval max is 300s (clamped to 300s).".to_string())),
            Ok(v) => (v, None),
            Err(_) => (20, Some("Invalid interval; reset to 20s.".to_string())),
        };
        self.draft.ticker_interval_secs = secs;
        self.draft.sanitize();
        Ok(note)
    }
}

pub fn set_status_if_open(msg: &str) {
    let raw = SETTINGS_HWND.load(Ordering::Relaxed);
    if raw != 0 {
        let hwnd = HWND(raw as *mut core::ffi::c_void);
        set_child_text(hwnd, ID_STATUS_LABEL, msg);
    }
}

pub fn close_if_open() {
    let raw = SETTINGS_HWND.load(Ordering::Relaxed);
    if raw != 0 {
        unsafe {
            let _ = DestroyWindow(HWND(raw as *mut core::ffi::c_void));
        }
    }
}

pub fn open_or_focus(
    wallpaper_hwnd: HWND,
    config_msg: u32,
    shared_config: Arc<Mutex<AppConfig>>,
    monitor_labels: Vec<String>,
) {
    let existing = SETTINGS_HWND.load(Ordering::Relaxed);
    if existing != 0 {
        let hwnd = HWND(existing as *mut core::ffi::c_void);
        unsafe {
            let _ = ShowWindow(hwnd, SW_RESTORE);
            let _ = SetForegroundWindow(hwnd);
        }
        return;
    }

    let hinstance = match unsafe { GetModuleHandleW(None) } {
        Ok(h) => h,
        Err(_) => return,
    };

    unsafe {
        let _ = RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(preview_wnd_proc),
            hInstance: hinstance.into(),
            lpszClassName: w!("FerrariLayoutPreviewClass"),
            ..Default::default()
        });
        let _ = RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(settings_wnd_proc),
            hInstance: hinstance.into(),
            lpszClassName: w!("FerrariSettingsWindowClass"),
            hbrBackground: HBRUSH((windows::Win32::Graphics::Gdi::COLOR_BTNFACE.0 + 1) as *mut _),
            ..Default::default()
        });
    }

    let draft = shared_config
        .lock()
        .map(|g| g.clone())
        .unwrap_or_default();

    let dpi = unsafe { GetDpiForWindow(wallpaper_hwnd) };
    let dpi = if dpi == 0 { 96 } else { dpi as i32 };
    let s = |v: i32| (v * dpi + 48) / 96;

    let win_w = s(576);
    let win_h = s(696);

    let hwnd = match unsafe {
        CreateWindowExW(
            Default::default(),
            w!("FerrariSettingsWindowClass"),
            w!("Live Wallpaper — Customize"),
            WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX | WS_VISIBLE,
            140,
            90,
            win_w,
            win_h,
            None,
            None,
            Some(hinstance.into()),
            None,
        )
    } {
        Ok(h) => h,
        Err(_) => return,
    };

    let ui_font = create_system_ui_font(dpi);
    let preview_hwnd = build_controls(hwnd, hinstance.into(), s, ui_font, &monitor_labels, &draft);

    let mut state = Box::new(SettingsState {
        wallpaper_hwnd,
        config_msg,
        shared_config,
        draft,
        monitor_labels,
        scene_image_paths: Vec::new(),
        ui_font,
        preview_hwnd,
        hwnd,
    });
    state.rebuild_scene_combo();
    state.refresh_controls_from_draft();
    state.set_status("Changes apply live. Click Save to persist.");

    unsafe {
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, Box::into_raw(state) as isize);
        SETTINGS_HWND.store(hwnd.0 as isize, Ordering::Relaxed);
        let _ = SetTimer(Some(hwnd), TIMER_TOD_CLOCK_ID, 1000, None);
        let _ = ShowWindow(hwnd, SW_SHOW);
        let _ = SetForegroundWindow(hwnd);
    }
}

fn create_system_ui_font(dpi: i32) -> Option<HFONT> {
    unsafe {
        let mut ncm = NONCLIENTMETRICSW {
            cbSize: std::mem::size_of::<NONCLIENTMETRICSW>() as u32,
            ..Default::default()
        };
        if SystemParametersInfoW(
            SPI_GETNONCLIENTMETRICS,
            ncm.cbSize,
            Some(&mut ncm as *mut _ as *mut core::ffi::c_void),
            Default::default(),
        )
        .is_ok()
        {
            let lf: LOGFONTW = ncm.lfMessageFont;
            if lf.lfHeight != 0 && dpi > 0 {
                // Keep message font crisp at current window DPI
                let h = CreateFontIndirectW(&lf);
                if !h.0.is_null() {
                    return Some(h);
                }
            }
        }
        let h = GetStockObject(DEFAULT_GUI_FONT);
        if !h.0.is_null() {
            Some(HFONT(h.0))
        } else {
            None
        }
    }
}

fn apply_font(hwnd: HWND, font: Option<HFONT>) {
    if let Some(f) = font {
        unsafe {
            let _ = SendMessageW(hwnd, WM_SETFONT, Some(WPARAM(f.0 as usize)), Some(LPARAM(1)));
        }
    }
}

fn add_control(
    parent: HWND,
    hinstance: windows::Win32::Foundation::HINSTANCE,
    class: PCWSTR,
    text: PCWSTR,
    style: windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE,
    ex_style: windows::Win32::UI::WindowsAndMessaging::WINDOW_EX_STYLE,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    id: isize,
    font: Option<HFONT>,
) -> HWND {
    let hwnd = unsafe {
        CreateWindowExW(
            ex_style,
            class,
            text,
            WS_CHILD | WS_VISIBLE | style,
            x,
            y,
            w,
            h,
            Some(parent),
            Some(HMENU(id as *mut core::ffi::c_void)),
            Some(hinstance),
            None,
        )
        .unwrap_or_default()
    };
    if !hwnd.0.is_null() {
        apply_font(hwnd, font);
    }
    hwnd
}

fn build_controls(
    hwnd: HWND,
    hinstance: windows::Win32::Foundation::HINSTANCE,
    s: impl Fn(i32) -> i32,
    font: Option<HFONT>,
    monitor_labels: &[String],
    draft: &AppConfig,
) -> HWND {
    let group_style = windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE(BS_GROUPBOX as u32);
    let btn_style =
        windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE(BS_PUSHBUTTON as u32) | WS_TABSTOP;
    let chk_style =
        windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE(BS_AUTOCHECKBOX as u32) | WS_TABSTOP;
    let combo_style =
        windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE(CBS_DROPDOWNLIST as u32)
            | WS_TABSTOP;
    let edit_style =
        windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE(ES_AUTOHSCROLL as u32) | WS_TABSTOP;
    let num_edit_style = edit_style | windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE(ES_NUMBER as u32);
    let none_ex = Default::default();

    // Group 1: Background & Animation
    add_control(hwnd, hinstance, w!("BUTTON"), w!("Background && Animation"), group_style, none_ex, s(14), s(10), s(532), s(182), 0, font);
    add_control(hwnd, hinstance, w!("STATIC"), w!("Scene:"), Default::default(), none_ex, s(28), s(36), s(48), s(20), 0, font);
    let scene_cb = add_control(hwnd, hinstance, w!("COMBOBOX"), w!(""), combo_style, none_ex, s(78), s(32), s(210), s(260), ID_SCENE_COMBO, font);
    let _ = scene_cb;
    add_control(hwnd, hinstance, w!("BUTTON"), w!("Browse Image..."), btn_style, none_ex, s(298), s(31), s(156), s(26), ID_BROWSE_BTN, font);
    add_control(hwnd, hinstance, w!("BUTTON"), w!("Clear"), btn_style, none_ex, s(462), s(31), s(68), s(26), ID_CLEAR_IMG_BTN, font);
    add_control(hwnd, hinstance, w!("STATIC"), w!("Image: (none selected)"), Default::default(), none_ex, s(78), s(63), s(452), s(20), ID_IMG_LABEL, font);

    add_control(hwnd, hinstance, w!("STATIC"), w!("FPS:"), Default::default(), none_ex, s(28), s(93), s(36), s(20), 0, font);
    let fps_cb = add_control(hwnd, hinstance, w!("COMBOBOX"), w!(""), combo_style, none_ex, s(66), s(89), s(74), s(160), ID_FPS_COMBO, font);
    for fps in FPS_OPTIONS {
        let label = HSTRING::from(format!("{fps} FPS"));
        unsafe {
            let _ = SendMessageW(fps_cb, CB_ADDSTRING, None, Some(LPARAM(label.as_ptr() as isize)));
        }
    }

    add_control(hwnd, hinstance, w!("STATIC"), w!("Speed:"), Default::default(), none_ex, s(152), s(93), s(46), s(20), 0, font);
    let spd_cb = add_control(hwnd, hinstance, w!("COMBOBOX"), w!(""), combo_style, none_ex, s(200), s(89), s(74), s(160), ID_SPEED_COMBO, font);
    for spd in SPEED_OPTIONS {
        let label = HSTRING::from(format!("{spd}x"));
        unsafe {
            let _ = SendMessageW(spd_cb, CB_ADDSTRING, None, Some(LPARAM(label.as_ptr() as isize)));
        }
    }

    add_control(hwnd, hinstance, w!("STATIC"), w!("Monitor:"), Default::default(), none_ex, s(288), s(93), s(56), s(20), 0, font);
    let mon_cb = add_control(hwnd, hinstance, w!("COMBOBOX"), w!(""), combo_style, none_ex, s(346), s(89), s(184), s(160), ID_MONITOR_COMBO, font);
    for label in monitor_labels {
        let ws = HSTRING::from(label.as_str());
        unsafe {
            let _ = SendMessageW(mon_cb, CB_ADDSTRING, None, Some(LPARAM(ws.as_ptr() as isize)));
        }
    }

    add_control(hwnd, hinstance, w!("BUTTON"), w!("Pause animation (0% idle CPU)"), chk_style, none_ex, s(28), s(124), s(260), s(22), ID_PAUSE_CHECK, font);
    add_control(hwnd, hinstance, w!("BUTTON"), w!("BlendShift (smooth blend)"), chk_style, none_ex, s(300), s(124), s(230), s(22), ID_BLEND_CHECK, font);

    add_control(hwnd, hinstance, w!("BUTTON"), w!("Link colors to time of day"), chk_style, none_ex, s(28), s(154), s(192), s(22), ID_TOD_CHECK, font);
    let tod_cb = add_control(hwnd, hinstance, w!("COMBOBOX"), w!(""), combo_style, none_ex, s(226), s(152), s(166), s(260), ID_TOD_COMBO, font);
    for (_, lbl) in TOD_PRESETS {
        let ws = HSTRING::from(lbl);
        unsafe {
            let _ = SendMessageW(tod_cb, CB_ADDSTRING, None, Some(LPARAM(ws.as_ptr() as isize)));
        }
    }
    add_control(hwnd, hinstance, w!("STATIC"), w!(""), Default::default(), none_ex, s(402), s(156), s(130), s(20), ID_TOD_LABEL, font);

    // Group 2: Pane Layout (Interactive Drag Preview)
    add_control(hwnd, hinstance, w!("BUTTON"), w!("Pane Layout (Drag boxes to reposition live)"), group_style, none_ex, s(14), s(202), s(532), s(252), 0, font);

    let preview_hwnd = unsafe {
        CreateWindowExW(
            Default::default(),
            w!("FerrariLayoutPreviewClass"),
            w!(""),
            WS_CHILD | WS_VISIBLE | WS_BORDER,
            s(28),
            s(228),
            s(320),
            s(180),
            Some(hwnd),
            None,
            Some(hinstance),
            None,
        )
        .unwrap_or_default()
    };
    if !preview_hwnd.0.is_null() {
        let ps = Box::new(PreviewState::from_config(hwnd, draft));
        unsafe {
            SetWindowLongPtrW(preview_hwnd, GWLP_USERDATA, Box::into_raw(ps) as isize);
        }
    }

    // Right column controls for Ticker & Media
    add_control(hwnd, hinstance, w!("BUTTON"), w!("Show Ticker"), chk_style, none_ex, s(364), s(226), s(106), s(20), ID_SHOW_TICKER, font);
    let ts_cb = add_control(hwnd, hinstance, w!("COMBOBOX"), w!(""), combo_style, none_ex, s(472), s(224), s(60), s(120), ID_TICKER_SCALE, font);
    for lbl in ["Auto", "1x", "2x", "3x"] {
        let ws = HSTRING::from(lbl);
        unsafe {
            let _ = SendMessageW(ts_cb, CB_ADDSTRING, None, Some(LPARAM(ws.as_ptr() as isize)));
        }
    }
    add_control(hwnd, hinstance, w!("BUTTON"), w!("TL"), btn_style, none_ex, s(364), s(254), s(38), s(24), ID_T_TL, font);
    add_control(hwnd, hinstance, w!("BUTTON"), w!("TR"), btn_style, none_ex, s(406), s(254), s(38), s(24), ID_T_TR, font);
    add_control(hwnd, hinstance, w!("BUTTON"), w!("BL"), btn_style, none_ex, s(448), s(254), s(38), s(24), ID_T_BL, font);
    add_control(hwnd, hinstance, w!("BUTTON"), w!("BR"), btn_style, none_ex, s(490), s(254), s(38), s(24), ID_T_BR, font);

    add_control(hwnd, hinstance, w!("BUTTON"), w!("Show Media"), chk_style, none_ex, s(364), s(300), s(106), s(20), ID_SHOW_MEDIA, font);
    let ms_cb = add_control(hwnd, hinstance, w!("COMBOBOX"), w!(""), combo_style, none_ex, s(472), s(298), s(60), s(120), ID_MEDIA_SCALE, font);
    for lbl in ["Auto", "1x", "2x", "3x"] {
        let ws = HSTRING::from(lbl);
        unsafe {
            let _ = SendMessageW(ms_cb, CB_ADDSTRING, None, Some(LPARAM(ws.as_ptr() as isize)));
        }
    }
    add_control(hwnd, hinstance, w!("BUTTON"), w!("Show 64x64 album art"), chk_style, none_ex, s(364), s(328), s(166), s(20), ID_SHOW_ART, font);
    add_control(hwnd, hinstance, w!("BUTTON"), w!("TL"), btn_style, none_ex, s(364), s(354), s(38), s(24), ID_M_TL, font);
    add_control(hwnd, hinstance, w!("BUTTON"), w!("TR"), btn_style, none_ex, s(406), s(354), s(38), s(24), ID_M_TR, font);
    add_control(hwnd, hinstance, w!("BUTTON"), w!("BL"), btn_style, none_ex, s(448), s(354), s(38), s(24), ID_M_BL, font);
    add_control(hwnd, hinstance, w!("BUTTON"), w!("BR"), btn_style, none_ex, s(490), s(354), s(38), s(24), ID_M_BR, font);

    add_control(hwnd, hinstance, w!("STATIC"), w!("Tip: Drag TICKER or MEDIA inside the preview."), Default::default(), none_ex, s(28), s(419), s(320), s(20), 0, font);
    add_control(hwnd, hinstance, w!("BUTTON"), w!("Reset Layout"), btn_style, none_ex, s(364), s(414), s(164), s(26), ID_RESET_LAYOUT, font);

    // Group 3: Market Ticker
    add_control(hwnd, hinstance, w!("BUTTON"), w!("Market Ticker"), group_style, none_ex, s(14), s(464), s(532), s(132), 0, font);
    add_control(hwnd, hinstance, w!("STATIC"), w!("REST URL:"), Default::default(), none_ex, s(28), s(492), s(74), s(20), 0, font);
    add_control(hwnd, hinstance, w!("EDIT"), w!(""), edit_style, WS_EX_CLIENTEDGE, s(106), s(488), s(424), s(24), ID_TICKER_URL, font);

    add_control(hwnd, hinstance, w!("STATIC"), w!("Symbols:"), Default::default(), none_ex, s(28), s(526), s(74), s(20), 0, font);
    add_control(hwnd, hinstance, w!("EDIT"), w!(""), edit_style, WS_EX_CLIENTEDGE, s(106), s(522), s(210), s(24), ID_TICKER_SYMBOLS, font);
    add_control(hwnd, hinstance, w!("STATIC"), w!("Interval (10-300):"), Default::default(), none_ex, s(322), s(526), s(112), s(20), 0, font);
    add_control(hwnd, hinstance, w!("EDIT"), w!(""), num_edit_style, WS_EX_CLIENTEDGE, s(436), s(522), s(94), s(24), ID_TICKER_INTERVAL, font);

    add_control(hwnd, hinstance, w!("STATIC"), w!("Blank URL = MOCK. Supports Yahoo Finance, CoinGecko && JSON."), Default::default(), none_ex, s(28), s(561), s(386), s(20), 0, font);
    add_control(hwnd, hinstance, w!("BUTTON"), w!("Apply Ticker"), btn_style, none_ex, s(418), s(556), s(112), s(26), ID_APPLY_TICKER, font);

    // Footer status + action buttons
    add_control(hwnd, hinstance, w!("STATIC"), w!(""), Default::default(), none_ex, s(16), s(610), s(260), s(28), ID_STATUS_LABEL, font);
    add_control(hwnd, hinstance, w!("BUTTON"), w!("Reset All"), btn_style, none_ex, s(278), s(610), s(76), s(28), ID_RESET_ALL, font);
    add_control(hwnd, hinstance, w!("BUTTON"), w!("Save"), btn_style, none_ex, s(360), s(610), s(64), s(28), ID_SAVE_BTN, font);
    add_control(hwnd, hinstance, w!("BUTTON"), w!("Close"), btn_style, none_ex, s(430), s(610), s(56), s(28), ID_CLOSE_BTN, font);
    add_control(hwnd, hinstance, w!("BUTTON"), w!("Exit"), btn_style, none_ex, s(492), s(610), s(54), s(28), ID_EXIT_BTN, font);

    preview_hwnd
}

fn get_child(parent: HWND, id: isize) -> Option<HWND> {
    unsafe {
        let h = windows::Win32::UI::WindowsAndMessaging::GetDlgItem(Some(parent), id as i32).ok()?;
        if h.0.is_null() { None } else { Some(h) }
    }
}

fn send_child_msg(parent: HWND, id: isize, msg: u32, wparam: WPARAM, lparam: LPARAM) -> isize {
    if let Some(child) = get_child(parent, id) {
        unsafe { SendMessageW(child, msg, Some(wparam), Some(lparam)).0 }
    } else {
        -1
    }
}

fn set_checkbox(parent: HWND, id: isize, checked: bool) {
    let val = if checked { 1 } else { 0 };
    send_child_msg(parent, id, BM_SETCHECK, WPARAM(val), LPARAM(0));
}

fn get_checkbox(parent: HWND, id: isize) -> bool {
    send_child_msg(parent, id, BM_GETCHECK, WPARAM(0), LPARAM(0)) == 1
}

fn set_child_text(parent: HWND, id: isize, text: &str) {
    if let Some(child) = get_child(parent, id) {
        let ws = HSTRING::from(text);
        unsafe {
            let _ = SetWindowTextW(child, &ws);
        }
    }
}

fn get_child_text(parent: HWND, id: isize) -> String {
    let Some(child) = get_child(parent, id) else {
        return String::new();
    };
    unsafe {
        let len = GetWindowTextLengthW(child);
        if len <= 0 {
            return String::new();
        }
        let mut buf = vec![0u16; len as usize + 1];
        let copied = GetWindowTextW(child, &mut buf);
        String::from_utf16_lossy(&buf[..copied.max(0) as usize])
    }
}

fn pick_background_image(owner: HWND) -> Option<String> {
    let mut buffer = vec![0u16; 1024];
    // Double-null terminated filter string
    let filter: Vec<u16> = "Images & Canvas Cycle (*.png;*.jpg;*.jpeg;*.bmp;*.webp;*.gif;*.json)\0*.png;*.jpg;*.jpeg;*.bmp;*.webp;*.gif;*.json\0All Files (*.*)\0*.*\0\0"
        .encode_utf16()
        .collect();

    let mut ofn = OPENFILENAMEW {
        lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: owner,
        lpstrFilter: PCWSTR(filter.as_ptr()),
        lpstrFile: windows::core::PWSTR(buffer.as_mut_ptr()),
        nMaxFile: buffer.len() as u32,
        Flags: OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR,
        ..Default::default()
    };

    let ok = unsafe { GetOpenFileNameW(&mut ofn).as_bool() };
    if ok {
        let nul = buffer.iter().position(|&c| c == 0).unwrap_or(buffer.len());
        let path = String::from_utf16_lossy(&buffer[..nul]);
        if path.trim().is_empty() {
            None
        } else {
            Some(path)
        }
    } else {
        None
    }
}

unsafe extern "system" fn settings_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    unsafe {
        let state_ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut SettingsState;

        match msg {
            WM_COMMAND => {
                if state_ptr.is_null() {
                    return DefWindowProcW(hwnd, msg, wparam, lparam);
                }
                let state = &mut *state_ptr;
                let id = (wparam.0 & 0xFFFF) as isize;
                let code = ((wparam.0 >> 16) & 0xFFFF) as u32;

                match (id, code) {
                    (ID_SCENE_COMBO, CBN_SELCHANGE) => {
                        let sel = send_child_msg(hwnd, ID_SCENE_COMBO, CB_GETCURSEL, WPARAM(0), LPARAM(0));
                        if sel >= 0 {
                            let idx = sel as usize;
                            let builtin_count = state.leading_builtins().len();
                            if idx < builtin_count {
                                state.draft.scene = state.leading_builtins()[idx];
                                state.refresh_controls_from_draft();
                                state.commit(FLAG_REBUILD_BG);
                                state.set_status(&format!("Scene: {}", state.draft.scene.display_name()));
                            } else if let Some(path) =
                                state.scene_image_paths.get(idx - builtin_count).cloned()
                            {
                                let label = image_display_label(&path);
                                state.draft.add_custom_image(&path);
                                state.draft.custom_bg_path = Some(path);
                                state.draft.scene = ScenePreset::CustomImage;
                                state.refresh_controls_from_draft();
                                state.commit(FLAG_REBUILD_BG);
                                state.set_status(&format!("Scene: {label}"));
                            } else if let Some(path) = pick_background_image(hwnd) {
                                let label = image_display_label(&path);
                                state.draft.add_custom_image(&path);
                                state.draft.custom_bg_path = Some(path);
                                state.draft.scene = ScenePreset::CustomImage;
                                state.rebuild_scene_combo();
                                state.refresh_controls_from_draft();
                                state.commit(FLAG_REBUILD_BG);
                                state.set_status(&format!("Added scene: {label}"));
                            } else {
                                state.refresh_controls_from_draft();
                            }
                        }
                    }
                    (ID_BROWSE_BTN, BN_CLICKED_CODE) => {
                        if let Some(path) = pick_background_image(hwnd) {
                            let label = image_display_label(&path);
                            state.draft.add_custom_image(&path);
                            state.draft.custom_bg_path = Some(path);
                            state.draft.scene = ScenePreset::CustomImage;
                            state.rebuild_scene_combo();
                            state.refresh_controls_from_draft();
                            state.commit(FLAG_REBUILD_BG);
                            state.set_status(&format!("Added scene: {label}"));
                        }
                    }
                    (ID_CLEAR_IMG_BTN, BN_CLICKED_CODE) => {
                        state.draft.custom_bg_path = None;
                        if state.draft.scene == ScenePreset::CustomImage {
                            state.draft.scene = ScenePreset::DuskLake;
                        }
                        state.refresh_controls_from_draft();
                        state.commit(FLAG_REBUILD_BG);
                        state.set_status("Cleared custom image.");
                    }
                    (ID_FPS_COMBO, CBN_SELCHANGE) => {
                        let sel = send_child_msg(hwnd, ID_FPS_COMBO, CB_GETCURSEL, WPARAM(0), LPARAM(0));
                        if let Some(&fps) = FPS_OPTIONS.get(sel as usize) {
                            state.draft.fps = fps;
                            state.commit(FLAG_REFRESH_TIMER);
                            state.set_status(&format!("FPS cap set to {fps}."));
                        }
                    }
                    (ID_SPEED_COMBO, CBN_SELCHANGE) => {
                        let sel = send_child_msg(hwnd, ID_SPEED_COMBO, CB_GETCURSEL, WPARAM(0), LPARAM(0));
                        if let Some(&spd) = SPEED_OPTIONS.get(sel as usize) {
                            state.draft.cycle_speed = spd;
                            state.commit(FLAG_REFRESH_TIMER);
                            state.set_status(&format!("Cycle speed set to {spd}x."));
                        }
                    }
                    (ID_MONITOR_COMBO, CBN_SELCHANGE) => {
                        let sel = send_child_msg(hwnd, ID_MONITOR_COMBO, CB_GETCURSEL, WPARAM(0), LPARAM(0));
                        if sel >= 0 {
                            state.draft.monitor_index = sel as usize;
                            state.commit(FLAG_MONITOR);
                            state.set_status(&format!("Moved to monitor {}.", sel + 1));
                        }
                    }
                    (ID_PAUSE_CHECK, BN_CLICKED_CODE) => {
                        state.draft.paused = get_checkbox(hwnd, ID_PAUSE_CHECK);
                        state.commit(FLAG_REFRESH_TIMER);
                        state.set_status(if state.draft.paused {
                            "Animation paused (0% idle CPU)."
                        } else {
                            "Animation resumed."
                        });
                    }
                    (ID_BLEND_CHECK, BN_CLICKED_CODE) => {
                        state.draft.blend_shift = get_checkbox(hwnd, ID_BLEND_CHECK);
                        state.commit(FLAG_REFRESH_TIMER);
                        state.set_status(if state.draft.blend_shift {
                            "Cycle mode: Blend (smooth BlendShift)."
                        } else {
                            "Cycle mode: Standard (crisp retro steps)."
                        });
                    }
                    (ID_TOD_CHECK, BN_CLICKED_CODE) => {
                        state.draft.time_of_day = get_checkbox(hwnd, ID_TOD_CHECK);
                        if !state.draft.time_of_day {
                            state.draft.time_override_secs = None;
                            send_child_msg(hwnd, ID_TOD_COMBO, CB_SETCURSEL, WPARAM(0), LPARAM(0));
                        }
                        if let Some(cb) = get_child(hwnd, ID_TOD_COMBO) {
                            let _ = EnableWindow(cb, state.draft.time_of_day);
                        }
                        state.refresh_tod_label();
                        state.commit(FLAG_REFRESH_TIMER);
                        state.set_status(if state.draft.time_of_day {
                            "Time-of-day color linking enabled."
                        } else {
                            "Time-of-day color linking disabled."
                        });
                    }
                    (ID_TOD_COMBO, CBN_SELCHANGE) => {
                        let sel = send_child_msg(hwnd, ID_TOD_COMBO, CB_GETCURSEL, WPARAM(0), LPARAM(0));
                        if let Some(&(override_secs, label)) = TOD_PRESETS.get(sel as usize) {
                            state.draft.time_override_secs = override_secs;
                            state.refresh_tod_label();
                            state.commit(FLAG_REFRESH_TIMER);
                            state.set_status(&format!("Time of day: {label}"));
                        }
                    }
                    (ID_SHOW_TICKER, BN_CLICKED_CODE) => {
                        state.draft.show_ticker = get_checkbox(hwnd, ID_SHOW_TICKER);
                        state.sync_preview();
                        state.commit(FLAG_LAYOUT);
                    }
                    (ID_SHOW_MEDIA, BN_CLICKED_CODE) => {
                        state.draft.show_media = get_checkbox(hwnd, ID_SHOW_MEDIA);
                        state.sync_preview();
                        state.commit(FLAG_LAYOUT);
                    }
                    (ID_SHOW_ART, BN_CLICKED_CODE) => {
                        state.draft.show_album_art = get_checkbox(hwnd, ID_SHOW_ART);
                        state.commit(FLAG_LAYOUT);
                    }
                    (ID_TICKER_SCALE, CBN_SELCHANGE) => {
                        let sel = send_child_msg(hwnd, ID_TICKER_SCALE, CB_GETCURSEL, WPARAM(0), LPARAM(0));
                        if (0..=3).contains(&sel) {
                            state.draft.ticker_scale = sel as i32;
                            state.commit(FLAG_LAYOUT);
                        }
                    }
                    (ID_MEDIA_SCALE, CBN_SELCHANGE) => {
                        let sel = send_child_msg(hwnd, ID_MEDIA_SCALE, CB_GETCURSEL, WPARAM(0), LPARAM(0));
                        if (0..=3).contains(&sel) {
                            state.draft.media_scale = sel as i32;
                            state.commit(FLAG_LAYOUT);
                        }
                    }
                    (ID_T_TL, BN_CLICKED_CODE) => {
                        state.draft.snap_ticker(Corner::TopLeft);
                        state.sync_preview();
                        state.commit(FLAG_LAYOUT);
                    }
                    (ID_T_TR, BN_CLICKED_CODE) => {
                        state.draft.snap_ticker(Corner::TopRight);
                        state.sync_preview();
                        state.commit(FLAG_LAYOUT);
                    }
                    (ID_T_BL, BN_CLICKED_CODE) => {
                        state.draft.snap_ticker(Corner::BottomLeft);
                        state.sync_preview();
                        state.commit(FLAG_LAYOUT);
                    }
                    (ID_T_BR, BN_CLICKED_CODE) => {
                        state.draft.snap_ticker(Corner::BottomRight);
                        state.sync_preview();
                        state.commit(FLAG_LAYOUT);
                    }
                    (ID_M_TL, BN_CLICKED_CODE) => {
                        state.draft.snap_media(Corner::TopLeft);
                        state.sync_preview();
                        state.commit(FLAG_LAYOUT);
                    }
                    (ID_M_TR, BN_CLICKED_CODE) => {
                        state.draft.snap_media(Corner::TopRight);
                        state.sync_preview();
                        state.commit(FLAG_LAYOUT);
                    }
                    (ID_M_BL, BN_CLICKED_CODE) => {
                        state.draft.snap_media(Corner::BottomLeft);
                        state.sync_preview();
                        state.commit(FLAG_LAYOUT);
                    }
                    (ID_M_BR, BN_CLICKED_CODE) => {
                        state.draft.snap_media(Corner::BottomRight);
                        state.sync_preview();
                        state.commit(FLAG_LAYOUT);
                    }
                    (ID_RESET_LAYOUT, BN_CLICKED_CODE) => {
                        let def = AppConfig::default();
                        state.draft.ticker_x_pct = def.ticker_x_pct;
                        state.draft.ticker_y_pct = def.ticker_y_pct;
                        state.draft.media_x_pct = def.media_x_pct;
                        state.draft.media_y_pct = def.media_y_pct;
                        state.draft.ticker_scale = 0;
                        state.draft.media_scale = 0;
                        state.draft.show_ticker = true;
                        state.draft.show_media = true;
                        state.draft.show_album_art = true;
                        state.refresh_controls_from_draft();
                        state.commit(FLAG_LAYOUT);
                        state.set_status("Layout reset to default corners.");
                    }
                    (ID_APPLY_TICKER, BN_CLICKED_CODE) => match state.pull_ticker_fields() {
                        Ok(note) => {
                            state.refresh_controls_from_draft();
                            state.commit(FLAG_TICKER | FLAG_LAYOUT);
                            if let Some(msg) = note {
                                state.set_status(&msg);
                            } else {
                                let mode = if state.draft.ticker_url.is_empty() {
                                    "MOCK mode"
                                } else {
                                    "live URL"
                                };
                                state.set_status(&format!("Ticker applied ({mode})."));
                            }
                        }
                        Err(e) => state.set_status(&e),
                    },
                    (ID_SAVE_BTN, BN_CLICKED_CODE) => {
                        let note = match state.pull_ticker_fields() {
                            Ok(n) => n,
                            Err(e) => {
                                state.set_status(&e);
                                return LRESULT(0);
                            }
                        };
                        state.draft.sanitize();
                        state.refresh_controls_from_draft();
                        match state.draft.save() {
                            Ok(_) => {
                                state.commit(FLAG_TICKER | FLAG_LAYOUT);
                                if let Some(msg) = note {
                                    state.set_status(&format!("Saved. {msg}"));
                                } else {
                                    state.set_status("Saved cleanly to config.json.");
                                }
                            }
                            Err(e) => state.set_status(&format!("Save failed: {e}")),
                        }
                    }
                    (ID_RESET_ALL, BN_CLICKED_CODE) => {
                        let ans = MessageBoxW(
                            Some(hwnd),
                            w!("Reset all settings (scene, layout, and ticker URL) to defaults?"),
                            w!("Confirm Reset"),
                            MB_YESNO | MB_ICONQUESTION,
                        );
                        if ans == IDYES {
                            state.draft = AppConfig::default();
                            let _ = state.draft.save();
                            state.refresh_controls_from_draft();
                            state.commit(
                                FLAG_REBUILD_BG
                                    | FLAG_REFRESH_TIMER
                                    | FLAG_LAYOUT
                                    | FLAG_TICKER
                                    | FLAG_MONITOR,
                            );
                            state.set_status("All settings reset to defaults.");
                        }
                    }
                    (ID_CLOSE_BTN, BN_CLICKED_CODE) => {
                        let _ = DestroyWindow(hwnd);
                    }
                    (ID_EXIT_BTN, BN_CLICKED_CODE) => {
                        let _ = PostMessageW(
                            Some(state.wallpaper_hwnd),
                            state.config_msg,
                            WPARAM(FLAG_EXIT_APP),
                            LPARAM(0),
                        );
                        let _ = DestroyWindow(hwnd);
                    }
                    _ => {}
                }
                LRESULT(0)
            }
            // Internal notification from interactive drag preview canvas (WM_APP + 10)
            msg if msg == windows::Win32::UI::WindowsAndMessaging::WM_APP + 10 => {
                if !state_ptr.is_null() {
                    let state = &mut *state_ptr;
                    let ps_ptr = GetWindowLongPtrW(state.preview_hwnd, GWLP_USERDATA)
                        as *const PreviewState;
                    if !ps_ptr.is_null() {
                        let ps = &*ps_ptr;
                        state.draft.ticker_x_pct = ps.ticker_x_pct;
                        state.draft.ticker_y_pct = ps.ticker_y_pct;
                        state.draft.media_x_pct = ps.media_x_pct;
                        state.draft.media_y_pct = ps.media_y_pct;
                        state.commit(FLAG_LAYOUT);
                    }
                }
                LRESULT(0)
            }
            WM_TIMER => {
                if wparam.0 == TIMER_TOD_CLOCK_ID && !state_ptr.is_null() {
                    let state = &*state_ptr;
                    if state.draft.time_of_day && state.draft.time_override_secs.is_none() {
                        state.refresh_tod_label();
                    }
                }
                LRESULT(0)
            }
            WM_CLOSE => {
                let _ = DestroyWindow(hwnd);
                LRESULT(0)
            }
            WM_NCDESTROY => {
                let _ = KillTimer(Some(hwnd), TIMER_TOD_CLOCK_ID);
                SETTINGS_HWND.store(0, Ordering::Relaxed);
                if !state_ptr.is_null() {
                    SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                    let boxed = Box::from_raw(state_ptr);
                    if let Some(font) = boxed.ui_font {
                        // Only delete custom fonts (not stock DEFAULT_GUI_FONT).
                        let stock = GetStockObject(DEFAULT_GUI_FONT);
                        if font.0 != stock.0 {
                            let _ = DeleteObject(HGDIOBJ(font.0));
                        }
                    }
                    drop(boxed);
                }
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }
}

fn pt_in_rect(r: &RECT, x: i32, y: i32) -> bool {
    x >= r.left && x <= r.right && y >= r.top && y <= r.bottom
}

fn rgb(r: u8, g: u8, b: u8) -> COLORREF {
    COLORREF((r as u32) | ((g as u32) << 8) | ((b as u32) << 16))
}

unsafe extern "system" fn preview_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    unsafe {
        let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut PreviewState;

        match msg {
            WM_ERASEBKGND => LRESULT(1),
            WM_PAINT => {
                let mut ps_paint = PAINTSTRUCT::default();
                let hdc = BeginPaint(hwnd, &mut ps_paint);
                let mut rc = RECT::default();
                let _ = GetClientRect(hwnd, &mut rc);
                let cw = rc.right - rc.left;
                let ch = rc.bottom - rc.top;

                if !ptr.is_null() {
                    let st = &*ptr;
                    let (sky_col, water_col, accent_col) = match st.scene {
                        ScenePreset::AuroraFjord => (rgb(16, 46, 68), rgb(10, 32, 48), rgb(72, 228, 158)),
                        ScenePreset::SunsetMesa => (rgb(122, 42, 50), rgb(64, 24, 30), rgb(248, 178, 78)),
                        ScenePreset::RainyNeon => (rgb(22, 24, 48), rgb(12, 18, 34), rgb(218, 92, 152)),
                        ScenePreset::CustomImage => (rgb(34, 42, 58), rgb(24, 30, 44), rgb(120, 176, 220)),
                        ScenePreset::DuskLake => (rgb(44, 42, 86), rgb(18, 36, 72), rgb(242, 174, 112)),
                    };

                    let hy = (ch as f32 * 0.56) as i32;
                    let sky_br = CreateSolidBrush(sky_col);
                    let water_br = CreateSolidBrush(water_col);
                    let bar_br = CreateSolidBrush(rgb(18, 22, 32));
                    let acc_pen = CreatePen(PS_SOLID, 1, accent_col);

                    let _ = FillRect(hdc, &RECT { left: 0, top: 0, right: cw, bottom: hy }, sky_br);
                    let _ = FillRect(hdc, &RECT { left: 0, top: hy, right: cw, bottom: ch }, water_br);
                    let old_pen = SelectObject(hdc, HGDIOBJ(acc_pen.0));
                    let _ = windows::Win32::Graphics::Gdi::MoveToEx(hdc, 0, hy, None);
                    let _ = windows::Win32::Graphics::Gdi::LineTo(hdc, cw, hy);
                    let _ = SelectObject(hdc, old_pen);

                    // Simulated taskbar at bottom of mini desktop
                    let tb_h = (ch / 14).max(10);
                    let _ = FillRect(hdc, &RECT { left: 0, top: ch - tb_h, right: cw, bottom: ch }, bar_br);

                    let _ = DeleteObject(HGDIOBJ(sky_br.0));
                    let _ = DeleteObject(HGDIOBJ(water_br.0));
                    let _ = DeleteObject(HGDIOBJ(bar_br.0));
                    let _ = DeleteObject(HGDIOBJ(acc_pen.0));

                    let (t_rect, m_rect) = st.pane_rects(cw, ch);
                    let _ = SetBkMode(hdc, TRANSPARENT);
                    let gui_font = GetStockObject(DEFAULT_GUI_FONT);
                    let old_font = SelectObject(hdc, gui_font);

                    let draw_box = |rect: RECT, label: &str, visible: bool, active: bool, col: COLORREF| {
                        let bg = if visible {
                            rgb(13, 17, 26)
                        } else {
                            rgb(38, 44, 56)
                        };
                        let border_col = if active {
                            rgb(255, 255, 255)
                        } else if visible {
                            col
                        } else {
                            rgb(90, 98, 114)
                        };
                        let fill_br = CreateSolidBrush(bg);
                        let brd_br = CreateSolidBrush(border_col);
                        let _ = FillRect(hdc, &rect, fill_br);
                        let _ = FrameRect(hdc, &rect, brd_br);
                        let _ = DeleteObject(HGDIOBJ(fill_br.0));
                        let _ = DeleteObject(HGDIOBJ(brd_br.0));

                        let _ = SetTextColor(hdc, if visible { rgb(238, 243, 249) } else { rgb(140, 148, 162) });
                        let mut text: Vec<u16> = label.encode_utf16().collect();
                        let mut draw_r = rect;
                        let _ = DrawTextW(
                            hdc,
                            &mut text,
                            &mut draw_r,
                            DT_CENTER | DT_VCENTER | DT_SINGLELINE,
                        );
                    };

                    draw_box(
                        t_rect,
                        if st.show_ticker { "TICKER" } else { "TICKER (off)" },
                        st.show_ticker,
                        st.dragging == DragTarget::Ticker,
                        rgb(251, 191, 36),
                    );
                    draw_box(
                        m_rect,
                        if st.show_media { "MEDIA" } else { "MEDIA (off)" },
                        st.show_media,
                        st.dragging == DragTarget::Media,
                        rgb(74, 222, 128),
                    );

                    let _ = SelectObject(hdc, old_font);
                }

                let _ = EndPaint(hwnd, &ps_paint);
                LRESULT(0)
            }
            WM_LBUTTONDOWN => {
                if !ptr.is_null() {
                    let st = &mut *ptr;
                    let x = (lparam.0 & 0xFFFF) as i16 as i32;
                    let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
                    let mut rc = RECT::default();
                    let _ = GetClientRect(hwnd, &mut rc);
                    let (t_rect, m_rect) = st.pane_rects(rc.right - rc.left, rc.bottom - rc.top);

                    if st.show_media && pt_in_rect(&m_rect, x, y) {
                        st.dragging = DragTarget::Media;
                        st.drag_offset_x = x - m_rect.left;
                        st.drag_offset_y = y - m_rect.top;
                        let _ = SetCapture(hwnd);
                        let _ = InvalidateRect(Some(hwnd), None, false);
                    } else if st.show_ticker && pt_in_rect(&t_rect, x, y) {
                        st.dragging = DragTarget::Ticker;
                        st.drag_offset_x = x - t_rect.left;
                        st.drag_offset_y = y - t_rect.top;
                        let _ = SetCapture(hwnd);
                        let _ = InvalidateRect(Some(hwnd), None, false);
                    }
                }
                LRESULT(0)
            }
            WM_MOUSEMOVE => {
                if !ptr.is_null() {
                    let st = &mut *ptr;
                    if st.dragging != DragTarget::None {
                        let x = (lparam.0 & 0xFFFF) as i16 as i32;
                        let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
                        let mut rc = RECT::default();
                        let _ = GetClientRect(hwnd, &mut rc);
                        let cw = rc.right - rc.left;
                        let ch = rc.bottom - rc.top;

                        let pad_x = (cw / 40).max(4);
                        let pad_top = (ch / 30).max(4);
                        let taskbar_h = (ch / 14).max(10);

                        let (t_rect, m_rect) = st.pane_rects(cw, ch);
                        let (pw, ph) = if st.dragging == DragTarget::Ticker {
                            (t_rect.right - t_rect.left, t_rect.bottom - t_rect.top)
                        } else {
                            (m_rect.right - m_rect.left, m_rect.bottom - m_rect.top)
                        };

                        let max_x = (cw - pw - pad_x * 2).max(1);
                        let max_y = (ch - ph - pad_top - taskbar_h).max(1);
                        let nx = ((x - st.drag_offset_x - pad_x) as f32 / max_x as f32).clamp(0.0, 1.0);
                        let ny = ((y - st.drag_offset_y - pad_top) as f32 / max_y as f32).clamp(0.0, 1.0);

                        // Gentle magnetic corner snapping (within 4% of edge) for super clean alignment
                        let snap = |v: f32| if v < 0.04 { 0.0 } else if v > 0.96 { 1.0 } else { v };
                        let (sx, sy) = (snap(nx), snap(ny));

                        if st.dragging == DragTarget::Ticker {
                            st.ticker_x_pct = sx;
                            st.ticker_y_pct = sy;
                        } else {
                            st.media_x_pct = sx;
                            st.media_y_pct = sy;
                        }

                        let _ = InvalidateRect(Some(hwnd), None, false);
                        let _ = PostMessageW(
                            Some(st.settings_hwnd),
                            windows::Win32::UI::WindowsAndMessaging::WM_APP + 10,
                            WPARAM(0),
                            LPARAM(0),
                        );
                    }
                }
                LRESULT(0)
            }
            WM_LBUTTONUP | WM_CAPTURECHANGED => {
                if !ptr.is_null() {
                    let st = &mut *ptr;
                    if st.dragging != DragTarget::None {
                        st.dragging = DragTarget::None;
                        if msg == WM_LBUTTONUP {
                            let _ = ReleaseCapture();
                        }
                        let _ = InvalidateRect(Some(hwnd), None, false);
                    }
                }
                let _ = POINT::default();
                LRESULT(0)
            }
            WM_NCDESTROY => {
                if !ptr.is_null() {
                    SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                    drop(Box::from_raw(ptr));
                }
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }
}
