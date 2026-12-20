use std::sync::atomic::{AtomicIsize, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use windows::Win32::Foundation::{
    COLORREF, ERROR_ALREADY_EXISTS, GetLastError, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM,
};
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BeginPaint, DIB_RGB_COLORS, EndPaint, EnumDisplayMonitors,
    GetDC, GetMonitorInfoW, HDC, HMONITOR, InvalidateRect, MONITORINFO, PAINTSTRUCT,
    RDW_ALLCHILDREN, RDW_INVALIDATE, RDW_UPDATENOW, RedrawWindow, ReleaseDC, ScreenToClient,
    SetDIBitsToDevice,
};
use windows::Win32::System::Console::SetConsoleCtrlHandler;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    MOD_ALT, MOD_CONTROL, RegisterHotKey, UnregisterHotKey,
};
use windows::Win32::UI::Shell::{
    NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW, Shell_NotifyIconW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreateIcon, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyIcon,
    DestroyMenu, DestroyWindow, DispatchMessageW, EnumWindows, FindWindowExW, FindWindowW,
    GWLP_USERDATA, GetCursorPos, GetMessageW, GetSystemMetrics, GetWindowLongPtrW, HICON,
    KillTimer, LWA_ALPHA, MF_CHECKED, MF_SEPARATOR, MF_STRING, MSG, PostMessageW, PostQuitMessage,
    RegisterClassW, RegisterWindowMessageW, SM_CXSCREEN, SM_CYSCREEN, SMTO_NORMAL, SW_SHOW,
    SWP_NOACTIVATE, SWP_SHOWWINDOW, SendMessageTimeoutW, SetForegroundWindow,
    SetLayeredWindowAttributes, SetParent, SetTimer, SetWindowLongPtrW, SetWindowPos, ShowWindow,
    TPM_BOTTOMALIGN, TPM_LEFTALIGN, TPM_RETURNCMD, TrackPopupMenu, TranslateMessage,
    WINDOW_EX_STYLE, WM_APP, WM_CLOSE, WM_DESTROY, WM_DISPLAYCHANGE, WM_ERASEBKGND, WM_HOTKEY,
    WM_LBUTTONDBLCLK, WM_LBUTTONUP, WM_NULL, WM_PAINT, WM_RBUTTONUP, WM_TIMER, WNDCLASSW,
    WS_CAPTION, WS_CHILD, WS_CLIPSIBLINGS, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
    WS_EX_TRANSPARENT, WS_MINIMIZEBOX, WS_SYSMENU, WS_VISIBLE,
};
use windows::core::{BOOL, w};

use crate::config::{AppConfig, ScenePreset};
use crate::media::{MediaSnapshot, spawn_media_listener};
use crate::palette::RgbQuad;
use crate::render::{DirtyRect, SceneState};
use crate::settings::{
    self, FLAG_EXIT_APP, FLAG_LAYOUT, FLAG_MONITOR, FLAG_REBUILD_BG, FLAG_REFRESH_TIMER,
    FLAG_TICKER,
};
use crate::ticker::{TickerConfig, TickerHandle, TickerSnapshot, spawn_ticker};

pub const WM_TICKER_UPDATE: u32 = WM_APP + 1;
pub const WM_MEDIA_UPDATE: u32 = WM_APP + 2;
const WM_TRAY_ICON: u32 = WM_APP + 3;
pub const WM_APP_CONFIG_CHANGED: u32 = WM_APP + 4;
pub const WM_OPEN_SETTINGS: u32 = WM_APP + 5;

const TIMER_CYCLE_ID: usize = 1;
const HOTKEY_QUIT_ID: i32 = 1;
const HOTKEY_SETTINGS_ID: i32 = 2;

const MENU_SETTINGS_ID: usize = 1001;
const MENU_PAUSE_ID: usize = 1002;
const MENU_NEXT_SCENE_ID: usize = 1003;
const MENU_QUIT_ID: usize = 1004;
const TRAY_ICON_ID: u32 = 1;

static GLOBAL_HWND: AtomicIsize = AtomicIsize::new(0);
static TASKBAR_CREATED_MSG: AtomicU64 = AtomicU64::new(0);

#[repr(C)]
struct BitmapInfo256 {
    header: BITMAPINFOHEADER,
    colors: [RgbQuad; 256],
}

#[derive(Clone, Copy, Debug)]
enum AttachMode {
    ClassicWorkerW { parent: HWND },
    Win11Progman { parent: HWND, defview: HWND },
    Windowed,
}

struct AppState {
    hwnd: HWND,
    scene: SceneState,
    bmi: BitmapInfo256,
    config: AppConfig,
    shared_config: Arc<Mutex<AppConfig>>,
    ticker_data: Arc<Mutex<TickerSnapshot>>,
    media_data: Arc<Mutex<MediaSnapshot>>,
    ticker_gen: Arc<AtomicU64>,
    ticker_handle: Option<TickerHandle>,
    attach: AttachMode,
    tray_icon: Option<HICON>,
    timer_running: bool,
}

impl AppState {
    fn new(
        hwnd: HWND,
        width: usize,
        height: usize,
        attach: AttachMode,
        config: AppConfig,
        shared_config: Arc<Mutex<AppConfig>>,
        ticker_data: Arc<Mutex<TickerSnapshot>>,
        media_data: Arc<Mutex<MediaSnapshot>>,
        ticker_gen: Arc<AtomicU64>,
    ) -> Self {
        let windowed = matches!(attach, AttachMode::Windowed);
        let t_snap = ticker_data.lock().map(|g| g.clone()).unwrap_or_default();
        let m_snap = media_data.lock().map(|g| g.clone()).unwrap_or_default();
        let (scene, _err) = SceneState::new(width, height, &config, windowed, &t_snap, &m_snap);
        let bmi = make_bmi(scene.width, scene.height, scene.stride, scene.palette.colors);

        Self {
            hwnd,
            scene,
            bmi,
            config,
            shared_config,
            ticker_data,
            media_data,
            ticker_gen,
            ticker_handle: None,
            attach,
            tray_icon: None,
            timer_running: false,
        }
    }

    fn is_windowed(&self) -> bool {
        matches!(self.attach, AttachMode::Windowed)
    }

    fn relayout_and_blit(&mut self, hdc: HDC) {
        let t_snap = self
            .ticker_data
            .lock()
            .map(|g| g.clone())
            .unwrap_or_default();
        let m_snap = self
            .media_data
            .lock()
            .map(|g| g.clone())
            .unwrap_or_default();
        let dirty = self
            .scene
            .relayout_panes(&self.config, self.is_windowed(), &t_snap, &m_snap);
        for r in dirty {
            self.blit_dirty(hdc, r);
        }
    }

    fn refresh_ticker_only(&mut self, hdc: HDC) {
        if !self.config.show_ticker {
            return;
        }
        // If media overlaps ticker, restore both and redraw in exact order.
        self.relayout_and_blit(hdc);
    }

    fn refresh_media_only(&mut self, hdc: HDC) {
        if !self.config.show_media {
            return;
        }
        self.relayout_and_blit(hdc);
    }

    fn rebuild_background(&mut self) -> Option<String> {
        let t_snap = self
            .ticker_data
            .lock()
            .map(|g| g.clone())
            .unwrap_or_default();
        let m_snap = self
            .media_data
            .lock()
            .map(|g| g.clone())
            .unwrap_or_default();
        let warning = self
            .scene
            .rebuild_background(&self.config, self.is_windowed(), &t_snap, &m_snap);
        self.bmi = make_bmi(
            self.scene.width,
            self.scene.height,
            self.scene.stride,
            self.scene.palette.colors,
        );
        warning
    }

    fn resize_surface(&mut self, new_w: usize, new_h: usize) {
        let t_snap = self
            .ticker_data
            .lock()
            .map(|g| g.clone())
            .unwrap_or_default();
        let m_snap = self
            .media_data
            .lock()
            .map(|g| g.clone())
            .unwrap_or_default();
        let _ = self
            .scene
            .resize(new_w, new_h, &self.config, self.is_windowed(), &t_snap, &m_snap);
        self.bmi = make_bmi(
            self.scene.width,
            self.scene.height,
            self.scene.stride,
            self.scene.palette.colors,
        );
    }

    fn sync_timer(&mut self) {
        unsafe {
            if self.timer_running {
                let _ = KillTimer(Some(self.hwnd), TIMER_CYCLE_ID);
                self.timer_running = false;
            }
            if !self.config.paused {
                let interval = self.config.timer_interval_ms();
                if SetTimer(Some(self.hwnd), TIMER_CYCLE_ID, interval, None) != 0 {
                    self.timer_running = true;
                }
            }
        }
    }

    fn tick_palette(&mut self) {
        self.scene.tick_palette(&self.config);
        self.bmi.colors = self.scene.palette.colors;
    }

    fn refresh_tod_now(&mut self) {
        self.scene.refresh_tod_now(&self.config);
        self.bmi.colors = self.scene.palette.colors;
    }

    fn restart_ticker_nonblocking(&mut self) {
        if let Some(old) = self.ticker_handle.take() {
            old.stop_nonblocking();
        }
        let tcfg = TickerConfig::from_app_config(&self.config);
        let hwnd_raw = self.hwnd.0 as isize;
        self.ticker_handle = Some(spawn_ticker(
            tcfg,
            Arc::clone(&self.ticker_data),
            Arc::clone(&self.ticker_gen),
            move || unsafe {
                let _ = PostMessageW(
                    Some(HWND(hwnd_raw as *mut core::ffi::c_void)),
                    WM_TICKER_UPDATE,
                    WPARAM(0),
                    LPARAM(0),
                );
            },
        ));
    }

    fn blit_full(&self, hdc: HDC) {
        unsafe {
            SetDIBitsToDevice(
                hdc,
                0,
                0,
                self.scene.width as u32,
                self.scene.height as u32,
                0,
                0,
                0,
                self.scene.height as u32,
                self.scene.framebuffer.as_ptr() as *const core::ffi::c_void,
                &self.bmi as *const BitmapInfo256 as *const BITMAPINFO,
                DIB_RGB_COLORS,
            );
        }
    }

    fn blit_dirty(&self, hdc: HDC, rect: DirtyRect) {
        let x0 = rect.x.max(0) as usize;
        let y0 = rect.y.max(0) as usize;
        let x1 = (rect.x + rect.w).min(self.scene.width as i32).max(0) as usize;
        let y1 = (rect.y + rect.h).min(self.scene.height as i32).max(0) as usize;
        if x0 >= x1 || y0 >= y1 {
            return;
        }
        let rw = (x1 - x0) as u32;
        let rh = (y1 - y0) as u32;
        let slice_bmi = BitmapInfo256 {
            header: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: self.scene.width as i32,
                biHeight: -(rh as i32),
                biPlanes: 1,
                biBitCount: 8,
                biCompression: BI_RGB.0,
                biSizeImage: (self.scene.stride * rh as usize) as u32,
                biXPelsPerMeter: 0,
                biYPelsPerMeter: 0,
                biClrUsed: 256,
                biClrImportant: 0,
            },
            colors: self.bmi.colors,
        };
        unsafe {
            let row_ptr = self.scene.framebuffer.as_ptr().add(y0 * self.scene.stride);
            SetDIBitsToDevice(
                hdc,
                x0 as i32,
                y0 as i32,
                rw,
                rh,
                x0 as i32,
                0,
                0,
                rh,
                row_ptr as *const core::ffi::c_void,
                &slice_bmi as *const BitmapInfo256 as *const BITMAPINFO,
                DIB_RGB_COLORS,
            );
        }
    }

    fn apply_monitor_switch(&mut self) {
        let monitors = list_monitors();
        let mon_idx = self
            .config
            .monitor_index
            .min(monitors.len().saturating_sub(1));
        self.config.monitor_index = mon_idx;
        let mon = monitors
            .get(mon_idx)
            .copied()
            .unwrap_or_else(fallback_monitor_rect);
        let new_w = (mon.right - mon.left).max(640) as usize;
        let new_h = (mon.bottom - mon.top).max(400) as usize;

        match self.attach {
            AttachMode::ClassicWorkerW { parent } => {
                let mut pt = POINT {
                    x: mon.left,
                    y: mon.top,
                };
                unsafe {
                    let _ = ScreenToClient(parent, &mut pt);
                    let _ = SetWindowPos(
                        self.hwnd,
                        None,
                        pt.x,
                        pt.y,
                        new_w as i32,
                        new_h as i32,
                        SWP_NOACTIVATE | SWP_SHOWWINDOW,
                    );
                }
                self.resize_surface(new_w, new_h);
            }
            AttachMode::Win11Progman { parent, defview } => {
                let mut pt = POINT {
                    x: mon.left,
                    y: mon.top,
                };
                unsafe {
                    let _ = ScreenToClient(parent, &mut pt);
                    let _ = SetWindowPos(
                        self.hwnd,
                        Some(defview),
                        pt.x,
                        pt.y,
                        new_w as i32,
                        new_h as i32,
                        SWP_NOACTIVATE | SWP_SHOWWINDOW,
                    );
                }
                self.resize_surface(new_w, new_h);
            }
            AttachMode::Windowed => {}
        }
    }

    fn reattach_desktop(&mut self) {
        if matches!(self.attach, AttachMode::Windowed) {
            return;
        }
        if let Ok(new_attach) = find_desktop_attach() {
            self.attach = new_attach;
            unsafe {
                match new_attach {
                    AttachMode::ClassicWorkerW { parent } => {
                        let _ = SetParent(self.hwnd, Some(parent));
                    }
                    AttachMode::Win11Progman { parent, .. } => {
                        let _ = SetParent(self.hwnd, Some(parent));
                        let _ = SetLayeredWindowAttributes(self.hwnd, COLORREF(0), 255, LWA_ALPHA);
                    }
                    AttachMode::Windowed => {}
                }
                add_tray_icon(self.hwnd, self.tray_icon);
            }
            self.apply_monitor_switch();
            unsafe {
                let _ = InvalidateRect(Some(self.hwnd), None, false);
            }
        }
    }
}

fn make_bmi(width: usize, height: usize, stride: usize, colors: [RgbQuad; 256]) -> BitmapInfo256 {
    BitmapInfo256 {
        header: BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width as i32,
            biHeight: -(height as i32),
            biPlanes: 1,
            biBitCount: 8,
            biCompression: BI_RGB.0,
            biSizeImage: (stride * height) as u32,
            biXPelsPerMeter: 0,
            biYPelsPerMeter: 0,
            biClrUsed: 256,
            biClrImportant: 0,
        },
        colors,
    }
}

fn fallback_monitor_rect() -> RECT {
    unsafe {
        RECT {
            left: 0,
            top: 0,
            right: GetSystemMetrics(SM_CXSCREEN).max(640),
            bottom: GetSystemMetrics(SM_CYSCREEN).max(400),
        }
    }
}

pub fn list_monitors() -> Vec<RECT> {
    unsafe extern "system" fn enum_proc(
        hmon: HMONITOR,
        _hdc: HDC,
        _rect: *mut RECT,
        lparam: LPARAM,
    ) -> BOOL {
        unsafe {
            let data = &mut *(lparam.0 as *mut Vec<RECT>);
            let mut info = MONITORINFO {
                cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            if GetMonitorInfoW(hmon, &mut info).as_bool() {
                data.push(info.rcMonitor);
            }
        }
        BOOL(1)
    }

    let mut rects: Vec<RECT> = Vec::new();
    unsafe {
        let _ = EnumDisplayMonitors(
            None,
            None,
            Some(enum_proc),
            LPARAM(&mut rects as *mut Vec<RECT> as isize),
        );
    }
    if rects.is_empty() {
        rects.push(fallback_monitor_rect());
    }
    rects
}

fn monitor_labels(rects: &[RECT]) -> Vec<String> {
    rects
        .iter()
        .enumerate()
        .map(|(i, r)| {
            format!(
                "Monitor {} ({}x{})",
                i + 1,
                (r.right - r.left).max(0),
                (r.bottom - r.top).max(0)
            )
        })
        .collect()
}

fn find_desktop_attach() -> Result<AttachMode, String> {
    unsafe {
        let progman =
            FindWindowW(w!("Progman"), None).map_err(|_| "Could not find Progman".to_string())?;
        if progman.0.is_null() {
            return Err("Progman handle is null".into());
        }

        let mut _result = 0usize;
        let _ = SendMessageTimeoutW(
            progman,
            0x052C,
            WPARAM(0xD),
            LPARAM(0x1),
            SMTO_NORMAL,
            1000,
            Some(&mut _result),
        );

        let mut sibling_workerw = HWND::default();
        unsafe extern "system" fn find_workerw(top: HWND, lparam: LPARAM) -> BOOL {
            unsafe {
                if let Ok(defview) = FindWindowExW(Some(top), None, w!("SHELLDLL_DefView"), None)
                    && !defview.0.is_null()
                    && let Ok(worker) = FindWindowExW(None, Some(top), w!("WorkerW"), None)
                    && !worker.0.is_null()
                {
                    *(lparam.0 as *mut HWND) = worker;
                    return BOOL(0);
                }
            }
            BOOL(1)
        }
        let _ = EnumWindows(
            Some(find_workerw),
            LPARAM(&mut sibling_workerw as *mut HWND as isize),
        );

        if !sibling_workerw.0.is_null() && sibling_workerw != progman {
            return Ok(AttachMode::ClassicWorkerW {
                parent: sibling_workerw,
            });
        }

        if let Ok(defview) = FindWindowExW(Some(progman), None, w!("SHELLDLL_DefView"), None)
            && !defview.0.is_null()
        {
            return Ok(AttachMode::Win11Progman {
                parent: progman,
                defview,
            });
        }

        Err("Failed to locate WorkerW or Progman SHELLDLL_DefView".into())
    }
}

fn find_existing_instance() -> Option<HWND> {
    unsafe {
        if let Ok(h) = FindWindowW(w!("FerrariLiveWallpaperClass"), None)
            && !h.0.is_null()
        {
            return Some(h);
        }
        if let Ok(progman) = FindWindowW(w!("Progman"), None)
            && !progman.0.is_null()
            && let Ok(h) = FindWindowExW(Some(progman), None, w!("FerrariLiveWallpaperClass"), None)
            && !h.0.is_null()
        {
            return Some(h);
        }
        let mut found = HWND::default();
        unsafe extern "system" fn scan(top: HWND, lparam: LPARAM) -> BOOL {
            unsafe {
                if let Ok(h) = FindWindowExW(Some(top), None, w!("FerrariLiveWallpaperClass"), None)
                    && !h.0.is_null()
                {
                    *(lparam.0 as *mut HWND) = h;
                    return BOOL(0);
                }
            }
            BOOL(1)
        }
        let _ = EnumWindows(Some(scan), LPARAM(&mut found as *mut HWND as isize));
        if !found.0.is_null() {
            Some(found)
        } else {
            None
        }
    }
}

fn create_tray_icon() -> Option<HICON> {
    let and_mask = [0u8; 16 * 2];
    let mut xor_bits = [0u8; 16 * 16 * 4];
    for y in 0..16 {
        for x in 0..16 {
            let i = (y * 16 + x) * 4;
            let (r, g, b) = if x == 0 || x == 15 || y == 0 || y == 15 {
                (48, 62, 88)
            } else if y < 9 {
                let dx = x as f32 - 9.5;
                let dy = y as f32 - 7.5;
                if dx * dx + dy * dy < 9.0 {
                    (252, 206, 132)
                } else {
                    (34 + y as u8 * 14, 38 + y as u8 * 8, 86 + y as u8 * 3)
                }
            } else {
                (19, 44 + ((x + y) % 3) as u8 * 18, 96 + ((x + y) % 3) as u8 * 16)
            };
            xor_bits[i] = b;
            xor_bits[i + 1] = g;
            xor_bits[i + 2] = r;
            xor_bits[i + 3] = 255;
        }
    }
    unsafe { CreateIcon(None, 16, 16, 1, 32, and_mask.as_ptr(), xor_bits.as_ptr()).ok() }
}

fn add_tray_icon(hwnd: HWND, icon: Option<HICON>) {
    let mut tip = [0u16; 128];
    let text = "Live Wallpaper (Click to customize, Ctrl+Alt+Q to exit)";
    for (i, ch) in text.encode_utf16().take(127).enumerate() {
        tip[i] = ch;
    }
    let nid = NOTIFYICONDATAW {
        cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: TRAY_ICON_ID,
        uFlags: NIF_MESSAGE
            | NIF_TIP
            | if icon.is_some() {
                NIF_ICON
            } else {
                Default::default()
            },
        uCallbackMessage: WM_TRAY_ICON,
        hIcon: icon.unwrap_or_default(),
        szTip: tip,
        ..Default::default()
    };
    unsafe {
        let _ = Shell_NotifyIconW(NIM_ADD, &nid);
    }
}

fn remove_tray_icon(hwnd: HWND) {
    let nid = NOTIFYICONDATAW {
        cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: TRAY_ICON_ID,
        ..Default::default()
    };
    unsafe {
        let _ = Shell_NotifyIconW(NIM_DELETE, &nid);
    }
}

unsafe extern "system" fn ctrl_handler(_ctrl_type: u32) -> BOOL {
    let raw = GLOBAL_HWND.load(Ordering::Relaxed);
    if raw != 0 {
        unsafe {
            let _ = PostMessageW(
                Some(HWND(raw as *mut core::ffi::c_void)),
                WM_CLOSE,
                WPARAM(0),
                LPARAM(0),
            );
        }
        return BOOL(1);
    }
    BOOL(0)
}

pub fn run(windowed: bool, open_settings_on_start: bool, mut config: AppConfig) -> Result<(), String> {
    config.sanitize();

    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }

    // Single-instance guard: prevent duplicate wallpapers fighting over WorkerW.
    let _instance_mutex = if !windowed {
        unsafe {
            let m = CreateMutexW(None, false, w!("Local\\FerrariLiveWallpaperSingleInstance"));
            if GetLastError() == ERROR_ALREADY_EXISTS {
                if let Some(existing) = find_existing_instance() {
                    let _ = PostMessageW(Some(existing), WM_OPEN_SETTINGS, WPARAM(0), LPARAM(0));
                }
                println!("Live wallpaper is already running; opened Customize window.");
                return Ok(());
            }
            m.ok()
        }
    } else {
        None
    };

    let monitors = list_monitors();
    let mon_idx = config.monitor_index.min(monitors.len().saturating_sub(1));
    config.monitor_index = mon_idx;
    let mon = monitors[mon_idx];
    let width = (mon.right - mon.left).max(640) as usize;
    let height = (mon.bottom - mon.top).max(400) as usize;

    let attach = if windowed {
        AttachMode::Windowed
    } else {
        find_desktop_attach()?
    };

    let (parent, ex_style, style, win_x, win_y, win_w, win_h) = match attach {
        AttachMode::Windowed => {
            let w = (width as i32).min(1280);
            let h = (height as i32).min(720);
            (
                None,
                WINDOW_EX_STYLE(0),
                WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX | WS_VISIBLE,
                100,
                80,
                w,
                h,
            )
        }
        AttachMode::ClassicWorkerW { parent } => {
            let mut pt = POINT {
                x: mon.left,
                y: mon.top,
            };
            unsafe {
                let _ = ScreenToClient(parent, &mut pt);
            }
            (
                Some(parent),
                WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT,
                WS_CHILD | WS_VISIBLE | WS_CLIPSIBLINGS,
                pt.x,
                pt.y,
                width as i32,
                height as i32,
            )
        }
        AttachMode::Win11Progman { parent, .. } => {
            let mut pt = POINT {
                x: mon.left,
                y: mon.top,
            };
            unsafe {
                let _ = ScreenToClient(parent, &mut pt);
            }
            (
                Some(parent),
                WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT,
                WS_CHILD | WS_VISIBLE | WS_CLIPSIBLINGS,
                pt.x,
                pt.y,
                width as i32,
                height as i32,
            )
        }
    };

    let (fb_w, fb_h) = if matches!(attach, AttachMode::Windowed) {
        (win_w as usize, win_h as usize)
    } else {
        (width, height)
    };

    let hinstance = unsafe { GetModuleHandleW(None).map_err(|e| e.to_string())? };
    let class_name = w!("FerrariLiveWallpaperClass");
    unsafe {
        let _ = RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(wnd_proc),
            hInstance: hinstance.into(),
            lpszClassName: class_name,
            ..Default::default()
        });
        let tb_msg = RegisterWindowMessageW(w!("TaskbarCreated"));
        TASKBAR_CREATED_MSG.store(tb_msg as u64, Ordering::Relaxed);
    }

    let hwnd = unsafe {
        CreateWindowExW(
            ex_style,
            class_name,
            w!("Ferrari Live Wallpaper"),
            style,
            win_x,
            win_y,
            win_w,
            win_h,
            parent,
            None,
            Some(hinstance.into()),
            None,
        )
        .map_err(|e| format!("CreateWindowExW failed: {e}"))?
    };

    match attach {
        AttachMode::Win11Progman { defview, .. } => unsafe {
            let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), 255, LWA_ALPHA);
            let _ = SetWindowPos(
                hwnd,
                Some(defview),
                win_x,
                win_y,
                win_w,
                win_h,
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
        },
        AttachMode::ClassicWorkerW { .. } => unsafe {
            let _ = SetWindowPos(
                hwnd,
                None,
                win_x,
                win_y,
                win_w,
                win_h,
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
        },
        AttachMode::Windowed => unsafe {
            let _ = ShowWindow(hwnd, SW_SHOW);
        },
    }

    let shared_config = Arc::new(Mutex::new(config.clone()));
    let ticker_data = Arc::new(Mutex::new(TickerSnapshot::default()));
    let media_data = Arc::new(Mutex::new(MediaSnapshot::default()));
    let ticker_gen = Arc::new(AtomicU64::new(0));

    let mut state = Box::new(AppState::new(
        hwnd,
        fb_w,
        fb_h,
        attach,
        config.clone(),
        Arc::clone(&shared_config),
        Arc::clone(&ticker_data),
        Arc::clone(&media_data),
        Arc::clone(&ticker_gen),
    ));

    let tray_icon = create_tray_icon();
    state.tray_icon = tray_icon;
    state.restart_ticker_nonblocking();
    state.sync_timer();

    unsafe {
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, Box::into_raw(state) as isize);
        GLOBAL_HWND.store(hwnd.0 as isize, Ordering::Relaxed);
        let _ = SetConsoleCtrlHandler(Some(ctrl_handler), true);
        let _ = RegisterHotKey(
            Some(hwnd),
            HOTKEY_QUIT_ID,
            MOD_CONTROL | MOD_ALT,
            'Q' as u32,
        );
        let _ = RegisterHotKey(
            Some(hwnd),
            HOTKEY_SETTINGS_ID,
            MOD_CONTROL | MOD_ALT,
            'S' as u32,
        );
        add_tray_icon(hwnd, tray_icon);
        let _ = InvalidateRect(Some(hwnd), None, false);
    }

    let hwnd_raw = hwnd.0 as isize;
    let media_handle = spawn_media_listener(media_data, move || unsafe {
        let _ = PostMessageW(
            Some(HWND(hwnd_raw as *mut core::ffi::c_void)),
            WM_MEDIA_UPDATE,
            WPARAM(0),
            LPARAM(0),
        );
    });

    if open_settings_on_start {
        let labels = monitor_labels(&list_monitors());
        settings::open_or_focus(hwnd, WM_APP_CONFIG_CHANGED, Arc::clone(&shared_config), labels);
    }

    let mode_label = match attach {
        AttachMode::ClassicWorkerW { .. } => "WorkerW (classic)",
        AttachMode::Win11Progman { .. } => "Progman child behind SHELLDLL_DefView (Win11 24H2+)",
        AttachMode::Windowed => "Windowed preview",
    };
    println!(
        "Live wallpaper running [{mode_label}] at {fb_w}x{fb_h} @ {} FPS [{}].",
        config.fps,
        config.scene.display_name()
    );
    println!("Customize: tray icon click or Ctrl+Alt+S | Exit: Ctrl+C, Ctrl+Alt+Q, or tray menu.");

    let mut msg = MSG::default();
    unsafe {
        while GetMessageW(&mut msg, None, 0, 0).into() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }

    // Graceful teardown
    settings::close_if_open();
    media_handle.stop();

    unsafe {
        let _ = KillTimer(Some(hwnd), TIMER_CYCLE_ID);
        let _ = UnregisterHotKey(Some(hwnd), HOTKEY_QUIT_ID);
        let _ = UnregisterHotKey(Some(hwnd), HOTKEY_SETTINGS_ID);
        remove_tray_icon(hwnd);
        GLOBAL_HWND.store(0, Ordering::Relaxed);

        let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut AppState;
        if !ptr.is_null() {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            let mut boxed = Box::from_raw(ptr);
            if let Some(th) = boxed.ticker_handle.take() {
                th.stop_nonblocking();
            }
            if let Some(icon) = boxed.tray_icon {
                let _ = DestroyIcon(icon);
            }
            let attach_after = boxed.attach;
            drop(boxed);

            match attach_after {
                AttachMode::ClassicWorkerW { parent }
                | AttachMode::Win11Progman { parent, .. } => {
                    let _ = RedrawWindow(
                        Some(parent),
                        None,
                        None,
                        RDW_INVALIDATE | RDW_ALLCHILDREN | RDW_UPDATENOW,
                    );
                }
                AttachMode::Windowed => {}
            }
        }
    }

    Ok(())
}

fn open_settings_dialog(state: &AppState) {
    let labels = monitor_labels(&list_monitors());
    settings::open_or_focus(
        state.hwnd,
        WM_APP_CONFIG_CHANGED,
        Arc::clone(&state.shared_config),
        labels,
    );
}

unsafe extern "system" fn wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    unsafe {
        let state_ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut AppState;
        let tb_msg = TASKBAR_CREATED_MSG.load(Ordering::Relaxed) as u32;
        if tb_msg != 0 && msg == tb_msg && !state_ptr.is_null() {
            (&mut *state_ptr).reattach_desktop();
            return LRESULT(0);
        }

        match msg {
            WM_ERASEBKGND => LRESULT(1),
            WM_PAINT => {
                let mut ps = PAINTSTRUCT::default();
                let hdc = BeginPaint(hwnd, &mut ps);
                if !state_ptr.is_null() {
                    (&*state_ptr).blit_full(hdc);
                }
                let _ = EndPaint(hwnd, &ps);
                LRESULT(0)
            }
            WM_TIMER => {
                if wparam.0 == TIMER_CYCLE_ID && !state_ptr.is_null() {
                    let state = &mut *state_ptr;
                    let ticker_pulsing = state.config.show_ticker
                        && state
                            .ticker_data
                            .lock()
                            .ok()
                            .and_then(|g| g.updated_at)
                            .map(|t| t.elapsed().as_millis() < 1100)
                            .unwrap_or(false);
                    if !state.config.paused || ticker_pulsing {
                        let hdc = GetDC(Some(hwnd));
                        if !hdc.0.is_null() {
                            if !state.config.paused {
                                state.tick_palette();
                            }
                            if ticker_pulsing {
                                state.refresh_ticker_only(hdc);
                            }
                            if !state.config.paused {
                                state.blit_full(hdc);
                            }
                            let _ = ReleaseDC(Some(hwnd), hdc);
                        }
                    }
                }
                LRESULT(0)
            }
            WM_TICKER_UPDATE => {
                if !state_ptr.is_null() {
                    let state = &mut *state_ptr;
                    let hdc = GetDC(Some(hwnd));
                    if !hdc.0.is_null() {
                        state.refresh_ticker_only(hdc);
                        let _ = ReleaseDC(Some(hwnd), hdc);
                    }
                }
                LRESULT(0)
            }
            WM_MEDIA_UPDATE => {
                if !state_ptr.is_null() {
                    let state = &mut *state_ptr;
                    let hdc = GetDC(Some(hwnd));
                    if !hdc.0.is_null() {
                        state.refresh_media_only(hdc);
                        let _ = ReleaseDC(Some(hwnd), hdc);
                    }
                }
                LRESULT(0)
            }
            WM_DISPLAYCHANGE => {
                if !state_ptr.is_null() {
                    let state = &mut *state_ptr;
                    state.apply_monitor_switch();
                    let _ = InvalidateRect(Some(hwnd), None, false);
                }
                LRESULT(0)
            }
            WM_OPEN_SETTINGS => {
                if !state_ptr.is_null() {
                    open_settings_dialog(&*state_ptr);
                }
                LRESULT(0)
            }
            WM_APP_CONFIG_CHANGED => {
                if !state_ptr.is_null() {
                    let state = &mut *state_ptr;
                    let flags = wparam.0;
                    if (flags & FLAG_EXIT_APP) != 0 {
                        let _ = DestroyWindow(hwnd);
                        return LRESULT(0);
                    }

                    if let Ok(mut guard) = state.shared_config.lock() {
                        guard.sanitize();
                        state.config = guard.clone();
                    }

                    if (flags & FLAG_MONITOR) != 0 {
                        state.apply_monitor_switch();
                    }
                    if (flags & FLAG_REBUILD_BG) != 0 {
                        if let Some(warning) = state.rebuild_background() {
                            settings::set_status_if_open(&warning);
                        }
                        let hdc = GetDC(Some(hwnd));
                        if !hdc.0.is_null() {
                            state.blit_full(hdc);
                            let _ = ReleaseDC(Some(hwnd), hdc);
                        }
                    } else if (flags & FLAG_LAYOUT) != 0 {
                        let hdc = GetDC(Some(hwnd));
                        if !hdc.0.is_null() {
                            state.relayout_and_blit(hdc);
                            let _ = ReleaseDC(Some(hwnd), hdc);
                        }
                    }
                    if (flags & FLAG_REFRESH_TIMER) != 0 {
                        state.sync_timer();
                        state.refresh_tod_now();
                        let hdc = GetDC(Some(hwnd));
                        if !hdc.0.is_null() {
                            state.blit_full(hdc);
                            let _ = ReleaseDC(Some(hwnd), hdc);
                        }
                    }
                    if (flags & FLAG_TICKER) != 0 {
                        state.restart_ticker_nonblocking();
                    }
                }
                LRESULT(0)
            }
            WM_HOTKEY => {
                match wparam.0 as i32 {
                    HOTKEY_QUIT_ID => {
                        let _ = DestroyWindow(hwnd);
                    }
                    HOTKEY_SETTINGS_ID if !state_ptr.is_null() => {
                        open_settings_dialog(&*state_ptr);
                    }
                    _ => {}
                }
                LRESULT(0)
            }
            WM_TRAY_ICON => {
                let event = lparam.0 as u32;
                if (event == WM_LBUTTONUP || event == WM_LBUTTONDBLCLK) && !state_ptr.is_null() {
                    open_settings_dialog(&*state_ptr);
                } else if event == WM_RBUTTONUP && !state_ptr.is_null() {
                    let state = &mut *state_ptr;
                    let mut pt = POINT::default();
                    let _ = GetCursorPos(&mut pt);
                    if let Ok(menu) = CreatePopupMenu() {
                        let _ = AppendMenuW(
                            menu,
                            MF_STRING,
                            MENU_SETTINGS_ID,
                            w!("Customize / Settings..."),
                        );
                        let pause_flags = if state.config.paused {
                            MF_STRING | MF_CHECKED
                        } else {
                            MF_STRING
                        };
                        let _ = AppendMenuW(
                            menu,
                            pause_flags,
                            MENU_PAUSE_ID,
                            w!("Pause Animation"),
                        );
                        let _ = AppendMenuW(
                            menu,
                            MF_STRING,
                            MENU_NEXT_SCENE_ID,
                            w!("Next Scene"),
                        );
                        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
                        let _ = AppendMenuW(menu, MF_STRING, MENU_QUIT_ID, w!("Exit Wallpaper"));

                        let _ = SetForegroundWindow(hwnd);
                        let cmd = TrackPopupMenu(
                            menu,
                            TPM_LEFTALIGN | TPM_BOTTOMALIGN | TPM_RETURNCMD,
                            pt.x,
                            pt.y,
                            Some(0),
                            hwnd,
                            None,
                        );
                        let _ = PostMessageW(Some(hwnd), WM_NULL, WPARAM(0), LPARAM(0));
                        let _ = DestroyMenu(menu);

                        match cmd.0 as usize {
                            MENU_SETTINGS_ID => open_settings_dialog(state),
                            MENU_PAUSE_ID => {
                                state.config.paused = !state.config.paused;
                                if let Ok(mut g) = state.shared_config.lock() {
                                    g.paused = state.config.paused;
                                }
                                let _ = state.config.save();
                                state.sync_timer();
                            }
                            MENU_NEXT_SCENE_ID => {
                                state.config.scene = match state.config.scene {
                                    ScenePreset::DuskLake => ScenePreset::AuroraFjord,
                                    ScenePreset::AuroraFjord => ScenePreset::SunsetMesa,
                                    ScenePreset::SunsetMesa => ScenePreset::RainyNeon,
                                    ScenePreset::RainyNeon | ScenePreset::CustomImage => {
                                        ScenePreset::DuskLake
                                    }
                                };
                                if let Ok(mut g) = state.shared_config.lock() {
                                    g.scene = state.config.scene;
                                }
                                let _ = state.config.save();
                                let _ = state.rebuild_background();
                                let hdc = GetDC(Some(hwnd));
                                if !hdc.0.is_null() {
                                    state.blit_full(hdc);
                                    let _ = ReleaseDC(Some(hwnd), hdc);
                                }
                            }
                            MENU_QUIT_ID => {
                                let _ = DestroyWindow(hwnd);
                            }
                            _ => {}
                        }
                    }
                }
                LRESULT(0)
            }
            WM_CLOSE => {
                let _ = DestroyWindow(hwnd);
                LRESULT(0)
            }
            WM_DESTROY => {
                settings::close_if_open();
                PostQuitMessage(0);
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }
}
