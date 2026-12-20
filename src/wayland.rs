//! Pure-CPU Wayland backend using `wl_shm` (`Xrgb8888`) double-buffered shared memory.
//!
//! - Default mode: `wlr-layer-shell` (`zwlr_layer_shell_v1`) on `Layer::Background`,
//!   anchored to all 4 edges with `exclusive_zone(-1)`, `KeyboardInteractivity::None`,
//!   and an empty input region so clicks pass through to the desktop.
//!   Works on Sway, Hyprland, River, Niri, Wayfire, Labwc, and other wlroots-compatible compositors.
//! - Preview mode (`--windowed`): standard `xdg-shell` (`xdg_wm_base`) resizable window.

use std::ffi::CString;
use std::fs::File;
use std::io::ErrorKind;
use std::os::fd::{AsFd, AsRawFd, FromRawFd, RawFd};
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use memmap2::MmapMut;
use wayland_client::backend::WaylandError;
use wayland_client::protocol::wl_buffer::{self, WlBuffer};
use wayland_client::protocol::wl_compositor::WlCompositor;
use wayland_client::protocol::wl_output::{self, WlOutput};
use wayland_client::protocol::wl_region::WlRegion;
use wayland_client::protocol::wl_registry::{self, WlRegistry};
use wayland_client::protocol::wl_shm::{Format, WlShm};
use wayland_client::protocol::wl_shm_pool::WlShmPool;
use wayland_client::protocol::wl_surface::WlSurface;
use wayland_client::{Connection, Dispatch, Proxy, QueueHandle, WEnum, delegate_noop};
use wayland_protocols::xdg::shell::client::xdg_surface::{self, XdgSurface};
use wayland_protocols::xdg::shell::client::xdg_toplevel::{self, XdgToplevel};
use wayland_protocols::xdg::shell::client::xdg_wm_base::{self, XdgWmBase};
use wayland_protocols_wlr::layer_shell::v1::client::zwlr_layer_shell_v1::{
    Layer, ZwlrLayerShellV1,
};
use wayland_protocols_wlr::layer_shell::v1::client::zwlr_layer_surface_v1::{
    self, Anchor, KeyboardInteractivity, ZwlrLayerSurfaceV1,
};

use crate::config::{AppConfig, config_path};
use crate::media::{MediaSnapshot, spawn_media_listener};
use crate::render::{DirtyRect, SceneState};
use crate::ticker::{TickerConfig, TickerSnapshot, spawn_ticker};

static WAKE_WRITE_FD: AtomicI32 = AtomicI32::new(-1);
static SIGNAL_EXIT: AtomicBool = AtomicBool::new(false);
static SHM_COUNTER: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Debug)]
struct OutputInfo {
    registry_name: u32,
    proxy: WlOutput,
    name: String,
    description: String,
    width: u32,
    height: u32,
    scale: i32,
}

struct ShmSlot {
    _file: File,
    mmap: MmapMut,
    pool: WlShmPool,
    buffer: WlBuffer,
    busy: Arc<AtomicBool>,
    width: usize,
    height: usize,
    needs_full: bool,
    pending_dirty: Vec<DirtyRect>,
}

impl ShmSlot {
    fn create(
        shm: &WlShm,
        qh: &QueueHandle<WaylandState>,
        width: usize,
        height: usize,
    ) -> Result<Self, String> {
        let stride = width
            .checked_mul(4)
            .ok_or_else(|| "Buffer width overflow".to_string())?;
        let byte_len = stride
            .checked_mul(height)
            .ok_or_else(|| "Buffer size overflow".to_string())?;
        let size_i32 = i32::try_from(byte_len).map_err(|_| "Buffer exceeds i32 size".to_string())?;
        let w_i32 = i32::try_from(width).map_err(|_| "Width exceeds i32".to_string())?;
        let h_i32 = i32::try_from(height).map_err(|_| "Height exceeds i32".to_string())?;
        let stride_i32 = i32::try_from(stride).map_err(|_| "Stride exceeds i32".to_string())?;

        let file = create_shm_file(byte_len)?;
        let mmap = unsafe { MmapMut::map_mut(&file) }
            .map_err(|e| format!("mmap wl_shm buffer failed: {e}"))?;

        let pool = shm.create_pool(file.as_fd(), size_i32, qh, ());
        let busy = Arc::new(AtomicBool::new(false));
        let buffer = pool.create_buffer(
            0,
            w_i32,
            h_i32,
            stride_i32,
            Format::Xrgb8888,
            qh,
            Arc::clone(&busy),
        );

        Ok(Self {
            _file: file,
            mmap,
            pool,
            buffer,
            busy,
            width,
            height,
            needs_full: true,
            pending_dirty: Vec::new(),
        })
    }

    fn is_busy(&self) -> bool {
        self.busy.load(Ordering::Acquire)
    }

    fn pixels_mut(&mut self) -> &mut [u32] {
        let len = self.width * self.height;
        unsafe { std::slice::from_raw_parts_mut(self.mmap.as_mut_ptr() as *mut u32, len) }
    }
}

impl Drop for ShmSlot {
    fn drop(&mut self) {
        self.buffer.destroy();
        self.pool.destroy();
    }
}

struct WaylandState {
    compositor: Option<WlCompositor>,
    compositor_version: u32,
    shm: Option<WlShm>,
    layer_shell: Option<ZwlrLayerShellV1>,
    xdg_wm_base: Option<XdgWmBase>,
    outputs: Vec<OutputInfo>,
    configured: bool,
    should_exit: bool,
    logical_width: u32,
    logical_height: u32,
    pending_logical_size: Option<(u32, u32)>,
    output_scale: i32,
    size_changed: bool,
}

impl WaylandState {
    fn new() -> Self {
        Self {
            compositor: None,
            compositor_version: 0,
            shm: None,
            layer_shell: None,
            xdg_wm_base: None,
            outputs: Vec::new(),
            configured: false,
            should_exit: false,
            logical_width: 1280,
            logical_height: 720,
            pending_logical_size: None,
            output_scale: 1,
            size_changed: false,
        }
    }

    fn buffer_dimensions(&self) -> (usize, usize, i32) {
        let scale = self.output_scale.max(1);
        let bw = (self.logical_width.max(320) as usize).saturating_mul(scale as usize);
        let bh = (self.logical_height.max(240) as usize).saturating_mul(scale as usize);
        (bw, bh, scale)
    }
}

impl Dispatch<WlRegistry, ()> for WaylandState {
    fn event(
        state: &mut Self,
        registry: &WlRegistry,
        event: wl_registry::Event,
        _data: &(),
        _conn: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        match event {
            wl_registry::Event::Global {
                name,
                interface,
                version,
            } => match interface.as_str() {
                "wl_compositor" => {
                    let v = version.min(6);
                    state.compositor = Some(registry.bind::<WlCompositor, _, _>(name, v, qh, ()));
                    state.compositor_version = v;
                }
                "wl_shm" => {
                    state.shm = Some(registry.bind::<WlShm, _, _>(name, version.min(1), qh, ()));
                }
                "zwlr_layer_shell_v1" => {
                    state.layer_shell =
                        Some(registry.bind::<ZwlrLayerShellV1, _, _>(name, version.min(4), qh, ()));
                }
                "xdg_wm_base" => {
                    state.xdg_wm_base =
                        Some(registry.bind::<XdgWmBase, _, _>(name, version.min(6), qh, ()));
                }
                "wl_output" => {
                    let proxy = registry.bind::<WlOutput, _, _>(name, version.min(4), qh, name);
                    state.outputs.push(OutputInfo {
                        registry_name: name,
                        proxy,
                        name: String::new(),
                        description: String::new(),
                        width: 0,
                        height: 0,
                        scale: 1,
                    });
                }
                _ => {}
            },
            wl_registry::Event::GlobalRemove { name } => {
                if let Some(idx) = state.outputs.iter().position(|o| o.registry_name == name) {
            let out = state.outputs.remove(idx);
            if out.proxy.version() >= 3 {
                out.proxy.release();
            }
        }
            }
            _ => {}
        }
    }
}

impl Dispatch<WlOutput, u32> for WaylandState {
    fn event(
        state: &mut Self,
        _proxy: &WlOutput,
        event: wl_output::Event,
        registry_name: &u32,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
    ) {
        let Some(out) = state
            .outputs
            .iter_mut()
            .find(|o| o.registry_name == *registry_name)
        else {
            return;
        };
        match event {
            wl_output::Event::Mode {
                flags,
                width,
                height,
                ..
            } => {
                if let WEnum::Value(mode) = flags
                    && mode.contains(wl_output::Mode::Current)
                    && width > 0
                    && height > 0
                {
                    out.width = width as u32;
                    out.height = height as u32;
                } else if out.width == 0 && width > 0 && height > 0 {
                    out.width = width as u32;
                    out.height = height as u32;
                }
            }
            wl_output::Event::Scale { factor } => {
                out.scale = factor.max(1);
            }
            wl_output::Event::Name { name } => {
                out.name = name;
            }
            wl_output::Event::Description { description } => {
                out.description = description;
            }
            _ => {}
        }
    }
}

impl Dispatch<WlBuffer, Arc<AtomicBool>> for WaylandState {
    fn event(
        _state: &mut Self,
        _proxy: &WlBuffer,
        event: wl_buffer::Event,
        busy: &Arc<AtomicBool>,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
    ) {
        if matches!(event, wl_buffer::Event::Release) {
            busy.store(false, Ordering::Release);
        }
    }
}

impl Dispatch<ZwlrLayerSurfaceV1, ()> for WaylandState {
    fn event(
        state: &mut Self,
        proxy: &ZwlrLayerSurfaceV1,
        event: zwlr_layer_surface_v1::Event,
        _data: &(),
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
    ) {
        match event {
            zwlr_layer_surface_v1::Event::Configure {
                serial,
                width,
                height,
            } => {
                proxy.ack_configure(serial);
                let new_w = if width > 0 { width } else { state.logical_width };
                let new_h = if height > 0 {
                    height
                } else {
                    state.logical_height
                };
                if !state.configured || new_w != state.logical_width || new_h != state.logical_height
                {
                    state.logical_width = new_w;
                    state.logical_height = new_h;
                    state.size_changed = true;
                }
                state.configured = true;
            }
            zwlr_layer_surface_v1::Event::Closed => {
                state.should_exit = true;
            }
            _ => {}
        }
    }
}

impl Dispatch<XdgWmBase, ()> for WaylandState {
    fn event(
        _state: &mut Self,
        proxy: &XdgWmBase,
        event: xdg_wm_base::Event,
        _data: &(),
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
    ) {
        if let xdg_wm_base::Event::Ping { serial } = event {
            proxy.pong(serial);
        }
    }
}

impl Dispatch<XdgSurface, ()> for WaylandState {
    fn event(
        state: &mut Self,
        proxy: &XdgSurface,
        event: xdg_surface::Event,
        _data: &(),
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
    ) {
        if let xdg_surface::Event::Configure { serial } = event {
            proxy.ack_configure(serial);
            if let Some((w, h)) = state.pending_logical_size.take()
                && (w != state.logical_width || h != state.logical_height)
            {
                state.logical_width = w;
                state.logical_height = h;
                state.size_changed = true;
            }
            if !state.configured {
                state.size_changed = true;
            }
            state.configured = true;
        }
    }
}

impl Dispatch<XdgToplevel, ()> for WaylandState {
    fn event(
        state: &mut Self,
        _proxy: &XdgToplevel,
        event: xdg_toplevel::Event,
        _data: &(),
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
    ) {
        match event {
            xdg_toplevel::Event::Configure { width, height, .. } => {
                if width > 0 && height > 0 {
                    state.pending_logical_size = Some((width as u32, height as u32));
                }
            }
            xdg_toplevel::Event::Close => {
                state.should_exit = true;
            }
            _ => {}
        }
    }
}

delegate_noop!(WaylandState: ignore WlCompositor);
delegate_noop!(WaylandState: ignore WlShm);
delegate_noop!(WaylandState: ignore WlShmPool);
delegate_noop!(WaylandState: ignore WlSurface);
delegate_noop!(WaylandState: ignore WlRegion);
delegate_noop!(WaylandState: ignore ZwlrLayerShellV1);

pub fn run(windowed: bool, open_settings_on_start: bool, mut config: AppConfig) -> Result<(), String> {
    config.sanitize();

    if open_settings_on_start {
        println!(
            "Note: the native Win32 Settings UI is Windows-only. Edit {} or pass CLI flags (--scene, --image, --fps, --monitor, --symbols, --ticker-url).",
            config_path().display()
        );
    }

    let (wake_read, wake_write) = create_wakeup_pipe()?;
    let _wake_guard = WakePipeGuard {
        read_fd: wake_read,
        write_fd: wake_write,
    };
    WAKE_WRITE_FD.store(wake_write, Ordering::Release);
    SIGNAL_EXIT.store(false, Ordering::Release);
    install_signal_handlers();

    let conn = Connection::connect_to_env()
        .map_err(|e| format!("Failed to connect to Wayland compositor (is WAYLAND_DISPLAY set?): {e}"))?;
    let mut event_queue = conn.new_event_queue::<WaylandState>();
    let qh = event_queue.handle();

    let mut state = WaylandState::new();
    let _registry = conn.display().get_registry(&qh, ());

    // Roundtrip 1 discovers globals; roundtrip 2 collects wl_output Mode/Scale/Name events.
    event_queue
        .roundtrip(&mut state)
        .map_err(|e| format!("Wayland registry roundtrip failed: {e}"))?;
    event_queue
        .roundtrip(&mut state)
        .map_err(|e| format!("Wayland output roundtrip failed: {e}"))?;

    let compositor = state
        .compositor
        .clone()
        .ok_or_else(|| "Wayland compositor does not advertise wl_compositor".to_string())?;
    let shm = state
        .shm
        .clone()
        .ok_or_else(|| "Wayland compositor does not advertise wl_shm".to_string())?;

    let target_output = if !state.outputs.is_empty() {
        let idx = config.monitor_index.min(state.outputs.len() - 1);
        config.monitor_index = idx;
        let out = &state.outputs[idx];
        if out.width > 0 && out.height > 0 {
            let sc = out.scale.max(1) as u32;
            state.logical_width = (out.width / sc).max(640);
            state.logical_height = (out.height / sc).max(400);
        }
        state.output_scale = out.scale.max(1);
        Some(out.proxy.clone())
    } else {
        None
    };

    if windowed {
        state.logical_width = state.logical_width.min(1280);
        state.logical_height = state.logical_height.min(720);
        state.output_scale = 1;
    }

    let surface = compositor.create_surface(&qh, ());
    let mut layer_surface: Option<ZwlrLayerSurfaceV1> = None;
    let mut xdg_surface: Option<XdgSurface> = None;
    let mut xdg_toplevel: Option<XdgToplevel> = None;

    if windowed {
        let wm_base = state.xdg_wm_base.clone().ok_or_else(|| {
            "Wayland compositor does not advertise xdg_wm_base (required for --windowed)".to_string()
        })?;
        let xs = wm_base.get_xdg_surface(&surface, &qh, ());
        let top = xs.get_toplevel(&qh, ());
        top.set_title("Ferrari Live Wallpaper (Wayland)".into());
        top.set_app_id("ferrari-live-wallpaper".into());
        surface.commit();
        xdg_surface = Some(xs);
        xdg_toplevel = Some(top);
    } else {
        let layer_shell = state.layer_shell.clone().ok_or_else(|| {
            "Wayland compositor does not support zwlr_layer_shell_v1. Try Sway, Hyprland, River, Niri, Wayfire, Labwc, or run with --windowed.".to_string()
        })?;
        let empty_region = compositor.create_region(&qh, ());
        surface.set_input_region(Some(&empty_region));
        empty_region.destroy();

        let ls = layer_shell.get_layer_surface(
            &surface,
            target_output.as_ref(),
            Layer::Background,
            "ferrari-live-wallpaper".into(),
            &qh,
            (),
        );
        ls.set_anchor(Anchor::Top | Anchor::Bottom | Anchor::Left | Anchor::Right);
        ls.set_size(0, 0);
        ls.set_exclusive_zone(-1);
        ls.set_keyboard_interactivity(KeyboardInteractivity::None);
        surface.commit();
        layer_surface = Some(ls);
    }

    event_queue
        .roundtrip(&mut state)
        .map_err(|e| format!("Wayland surface configure roundtrip failed: {e}"))?;

    let (init_w, init_h, init_scale) = state.buffer_dimensions();
    let ticker_data = Arc::new(Mutex::new(TickerSnapshot::default()));
    let media_data = Arc::new(Mutex::new(MediaSnapshot::default()));
    let ticker_gen = Arc::new(AtomicU64::new(0));
    let ticker_dirty = Arc::new(AtomicBool::new(false));
    let media_dirty = Arc::new(AtomicBool::new(false));

    let t_snap = ticker_data.lock().map(|g| g.clone()).unwrap_or_default();
    let m_snap = media_data.lock().map(|g| g.clone()).unwrap_or_default();
    let (mut scene, bg_warning) =
        SceneState::new(init_w, init_h, &config, windowed, &t_snap, &m_snap);
    if let Some(warn) = bg_warning {
        eprintln!("Warning: {warn}");
    }

    let mut slots: [Option<ShmSlot>; 2] = [None, None];
    let mut needs_present = true;
    let mut current_scale = init_scale;
    state.size_changed = false;

    let td_notify = Arc::clone(&ticker_dirty);
    let ticker_handle = spawn_ticker(
        TickerConfig::from_app_config(&config),
        Arc::clone(&ticker_data),
        Arc::clone(&ticker_gen),
        move || {
            td_notify.store(true, Ordering::Release);
            write_wake_byte();
        },
    );

    let md_notify = Arc::clone(&media_dirty);
    let media_handle = spawn_media_listener(Arc::clone(&media_data), move || {
        md_notify.store(true, Ordering::Release);
        write_wake_byte();
    });

    let mode_label = if windowed {
        "Wayland xdg-shell preview"
    } else {
        "Wayland wlr-layer-shell (Background)"
    };
    println!(
        "Live wallpaper running [{mode_label}] at {init_w}x{init_h} (scale {init_scale}) @ {} FPS [{}].",
        config.fps,
        config.scene.display_name()
    );
    if !state.outputs.is_empty() {
        let names: Vec<String> = state
            .outputs
            .iter()
            .enumerate()
            .map(|(i, o)| {
                let label = if !o.name.is_empty() {
                    o.name.as_str()
                } else if !o.description.is_empty() {
                    o.description.as_str()
                } else {
                    "output"
                };
                format!("{i}: {label} ({}x{}@{}x)", o.width, o.height, o.scale.max(1))
            })
            .collect();
        println!("Outputs: {}", names.join(", "));
    }
    println!("Exit: Ctrl+C or SIGTERM.");

    let frame_interval = Duration::from_millis(config.timer_interval_ms() as u64);
    let mut next_tick = Instant::now() + frame_interval;
    let wl_fd = conn.as_fd().as_raw_fd();

    loop {
        if SIGNAL_EXIT.load(Ordering::Acquire) || state.should_exit {
            break;
        }

        drain_wakeup_pipe(wake_read);

        if state.configured && state.size_changed {
            let (bw, bh, sc) = state.buffer_dimensions();
            state.size_changed = false;
            current_scale = sc;
            let t_snap = ticker_data.lock().map(|g| g.clone()).unwrap_or_default();
            let m_snap = media_data.lock().map(|g| g.clone()).unwrap_or_default();
            let _ = scene.resize(bw, bh, &config, windowed, &t_snap, &m_snap);
            slots = [None, None];
            needs_present = true;
        }

        let t_changed = ticker_dirty.swap(false, Ordering::AcqRel);
        let m_changed = media_dirty.swap(false, Ordering::AcqRel);
        if (t_changed || m_changed) && state.configured {
            let t_snap = ticker_data.lock().map(|g| g.clone()).unwrap_or_default();
            let m_snap = media_data.lock().map(|g| g.clone()).unwrap_or_default();
            let dirty = scene.relayout_panes(&config, windowed, &t_snap, &m_snap);
            if !dirty.is_empty() {
                for slot in slots.iter_mut().flatten() {
                    if !slot.needs_full {
                        slot.pending_dirty.extend_from_slice(&dirty);
                    }
                }
                needs_present = true;
            }
        }

        let now = Instant::now();
        if state.configured && !config.paused && now >= next_tick {
            scene.tick_palette(&config);
            for slot in slots.iter_mut().flatten() {
                slot.needs_full = true;
                slot.pending_dirty.clear();
            }
            needs_present = true;
            next_tick = now + frame_interval;
        }

        if state.configured && needs_present {
            if let Some(slot_idx) = acquire_slot(&mut slots, &shm, &qh, scene.width, scene.height)? {
                let slot = slots[slot_idx].as_mut().unwrap();
                let damage_rects: Vec<DirtyRect>;
                if slot.needs_full {
                    let dst = slot.pixels_mut();
                    scene.render_xrgb8888(dst, scene.width);
                    slot.needs_full = false;
                    slot.pending_dirty.clear();
                    damage_rects = vec![DirtyRect {
                        x: 0,
                        y: 0,
                        w: scene.width as i32,
                        h: scene.height as i32,
                    }];
                } else {
                    damage_rects = std::mem::take(&mut slot.pending_dirty);
                    let dst = slot.pixels_mut();
                    for &r in &damage_rects {
                        scene.render_xrgb8888_rect(dst, scene.width, r);
                    }
                }

                slot.busy.store(true, Ordering::Release);
                surface.attach(Some(&slot.buffer), 0, 0);
                surface.set_buffer_scale(current_scale);
                for r in damage_rects {
                    if state.compositor_version >= 4 {
                        surface.damage_buffer(r.x, r.y, r.w, r.h);
                    } else {
                        let s = current_scale.max(1);
                        surface.damage(
                            r.x / s,
                            r.y / s,
                            (r.w + s - 1) / s,
                            (r.h + s - 1) / s,
                        );
                    }
                }
                surface.commit();
                needs_present = false;
            }
        }

        if let Err(e) = event_queue.dispatch_pending(&mut state) {
            return Err(format!("Wayland dispatch failed: {e}"));
        }

        let read_guard = match event_queue.prepare_read() {
            Some(g) => g,
            None => continue,
        };

        if let Err(e) = conn.flush() {
            if !matches!(&e, WaylandError::Io(io) if io.kind() == ErrorKind::WouldBlock) {
                return Err(format!("Wayland flush failed: {e}"));
            }
        }

        let timeout_ms: libc::c_int = if config.paused {
            -1
        } else if needs_present {
            // Wait for compositor wl_buffer.release instead of spinning CPU.
            -1
        } else {
            let rem = next_tick.saturating_duration_since(Instant::now());
            rem.as_millis().min(i32::MAX as u128) as libc::c_int
        };

        let mut fds = [
            libc::pollfd {
                fd: wl_fd,
                events: libc::POLLIN | libc::POLLERR | libc::POLLHUP,
                revents: 0,
            },
            libc::pollfd {
                fd: wake_read,
                events: libc::POLLIN,
                revents: 0,
            },
        ];

        let poll_res = unsafe { libc::poll(fds.as_mut_ptr(), fds.len() as libc::nfds_t, timeout_ms) };
        if poll_res < 0 {
            let err = std::io::Error::last_os_error();
            drop(read_guard);
            if err.kind() == ErrorKind::Interrupted {
                continue;
            }
            return Err(format!("poll failed: {err}"));
        }

        if (fds[0].revents & libc::POLLIN) != 0 {
            match read_guard.read() {
                Ok(_) => {
                    if let Err(e) = event_queue.dispatch_pending(&mut state) {
                        return Err(format!("Wayland dispatch failed: {e}"));
                    }
                }
                Err(WaylandError::Io(io)) if io.kind() == ErrorKind::WouldBlock => {}
                Err(e) => return Err(format!("Wayland read failed: {e}")),
            }
        } else {
            drop(read_guard);
            if (fds[0].revents & (libc::POLLERR | libc::POLLHUP)) != 0 {
                break;
            }
        }
    }

    // Graceful shutdown.
    ticker_handle.stop_nonblocking();
    media_handle.stop();
    drop(slots);
    if let Some(ls) = layer_surface {
        ls.destroy();
    }
    if let Some(top) = xdg_toplevel {
        top.destroy();
    }
    if let Some(xs) = xdg_surface {
        xs.destroy();
    }
    surface.destroy();
    let _ = conn.flush();

    Ok(())
}

fn acquire_slot(
    slots: &mut [Option<ShmSlot>; 2],
    shm: &WlShm,
    qh: &QueueHandle<WaylandState>,
    width: usize,
    height: usize,
) -> Result<Option<usize>, String> {
    for (i, slot) in slots.iter_mut().enumerate() {
        match slot {
            Some(s) if s.width == width && s.height == height => {
                if !s.is_busy() {
                    return Ok(Some(i));
                }
            }
            _ => {
                *slot = Some(ShmSlot::create(shm, qh, width, height)?);
                return Ok(Some(i));
            }
        }
    }
    Ok(None)
}

fn create_shm_file(size: usize) -> Result<File, String> {
    #[cfg(target_os = "linux")]
    {
        let fd = unsafe {
            libc::memfd_create(
                c"ferrari-live-wallpaper".as_ptr(),
                libc::MFD_CLOEXEC,
            )
        };
        if fd >= 0 {
            let file = unsafe { File::from_raw_fd(fd) };
            file.set_len(size as u64)
                .map_err(|e| format!("memfd set_len failed: {e}"))?;
            return Ok(file);
        }
    }

    let base = std::env::var("XDG_RUNTIME_DIR")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "/tmp".to_string());
    let pid = std::process::id();
    for attempt in 0..16u32 {
        let id = SHM_COUNTER.fetch_add(1, Ordering::Relaxed);
        let path_str = format!("{base}/ferrari-live-wallpaper-{pid}-{id}-{attempt}");
        let Ok(cpath) = CString::new(path_str) else {
            continue;
        };
        let fd = unsafe {
            libc::open(
                cpath.as_ptr(),
                libc::O_RDWR | libc::O_CREAT | libc::O_EXCL | libc::O_CLOEXEC,
                0o600 as libc::mode_t,
            )
        };
        if fd >= 0 {
            unsafe {
                libc::unlink(cpath.as_ptr());
            }
            let file = unsafe { File::from_raw_fd(fd) };
            file.set_len(size as u64)
                .map_err(|e| format!("shm temp set_len failed: {e}"))?;
            return Ok(file);
        }
    }
    Err("Failed to create anonymous shared memory file".into())
}

struct WakePipeGuard {
    read_fd: RawFd,
    write_fd: RawFd,
}

impl Drop for WakePipeGuard {
    fn drop(&mut self) {
        WAKE_WRITE_FD.store(-1, Ordering::Release);
        unsafe {
            libc::close(self.read_fd);
            libc::close(self.write_fd);
        }
    }
}

fn create_wakeup_pipe() -> Result<(RawFd, RawFd), String> {
    let mut fds = [0 as RawFd; 2];
    let rc = unsafe { libc::pipe(fds.as_mut_ptr()) };
    if rc != 0 {
        return Err(format!("pipe failed: {}", std::io::Error::last_os_error()));
    }
    for &fd in &fds {
        unsafe {
            let flags = libc::fcntl(fd, libc::F_GETFL);
            if flags >= 0 {
                libc::fcntl(fd, libc::F_SETFL, flags | libc::O_NONBLOCK);
            }
            let fd_flags = libc::fcntl(fd, libc::F_GETFD);
            if fd_flags >= 0 {
                libc::fcntl(fd, libc::F_SETFD, fd_flags | libc::FD_CLOEXEC);
            }
        }
    }
    Ok((fds[0], fds[1]))
}

fn write_wake_byte() {
    let fd = WAKE_WRITE_FD.load(Ordering::Acquire);
    if fd >= 0 {
        let byte: u8 = 1;
        unsafe {
            let _ = libc::write(fd, &byte as *const u8 as *const libc::c_void, 1);
        }
    }
}

fn drain_wakeup_pipe(read_fd: RawFd) {
    let mut buf = [0u8; 64];
    loop {
        let n = unsafe { libc::read(read_fd, buf.as_mut_ptr() as *mut libc::c_void, buf.len()) };
        if n <= 0 {
            break;
        }
    }
}

extern "C" fn handle_exit_signal(_sig: libc::c_int) {
    SIGNAL_EXIT.store(true, Ordering::Release);
    write_wake_byte();
}

fn install_signal_handlers() {
    unsafe {
        let mut sa: libc::sigaction = std::mem::zeroed();
        sa.sa_sigaction = handle_exit_signal as *const () as libc::sighandler_t;
        libc::sigemptyset(&mut sa.sa_mask);
        sa.sa_flags = 0;
        libc::sigaction(libc::SIGINT, &sa, std::ptr::null_mut());
        libc::sigaction(libc::SIGTERM, &sa, std::ptr::null_mut());
    }
}
