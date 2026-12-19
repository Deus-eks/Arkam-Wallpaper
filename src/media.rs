use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};

use windows::Foundation::TypedEventHandler;
use windows::Media::Control::{
    CurrentSessionChangedEventArgs, GlobalSystemMediaTransportControlsSession,
    GlobalSystemMediaTransportControlsSessionManager,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus, MediaPropertiesChangedEventArgs,
    PlaybackInfoChangedEventArgs,
};
use windows::Storage::Streams::{DataReader, IRandomAccessStreamReference, InputStreamOptions};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_WICPixelFormat32bppRGBA, IWICImagingFactory,
    WICBitmapDitherTypeNone, WICBitmapInterpolationModeFant, WICBitmapPaletteTypeCustom,
    WICDecodeMetadataCacheOnDemand,
};
use windows::Win32::System::Com::StructuredStorage::CreateStreamOnHGlobal;
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
use windows::Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize, RoUninitialize};
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

use crate::palette::idx;

pub const ART_SIZE: usize = 64;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlayState {
    Idle,
    Playing,
    Paused,
    Stopped,
}

#[derive(Clone, Debug)]
pub struct MediaSnapshot {
    pub title: String,
    pub artist: String,
    pub state: PlayState,
    /// Optional 64x64 quantized album art using palette indices `248..255`.
    pub art: Option<Vec<u8>>,
}

impl Default for MediaSnapshot {
    fn default() -> Self {
        Self {
            title: "Nothing playing".into(),
            artist: "Waiting for media".into(),
            state: PlayState::Idle,
            art: None,
        }
    }
}

struct SessionSub {
    session: GlobalSystemMediaTransportControlsSession,
    props_token: i64,
    playback_token: i64,
}

struct MediaContext {
    snapshot: Arc<Mutex<MediaSnapshot>>,
    last_track_key: Mutex<String>,
    last_art: Mutex<Option<Vec<u8>>>,
    active_sub: Mutex<Option<SessionSub>>,
    hwnd_raw: isize,
    notify_msg: u32,
}

impl MediaContext {
    fn post_update(&self) {
        unsafe {
            let _ = PostMessageW(
                Some(HWND(self.hwnd_raw as *mut core::ffi::c_void)),
                self.notify_msg,
                WPARAM(0),
                LPARAM(0),
            );
        }
    }

    fn clear_active_sub(&self) {
        if let Ok(mut guard) = self.active_sub.lock()
            && let Some(sub) = guard.take()
        {
            let _ = sub.session.RemoveMediaPropertiesChanged(sub.props_token);
            let _ = sub.session.RemovePlaybackInfoChanged(sub.playback_token);
        }
    }

    fn attach_session(self: &Arc<Self>, manager: &GlobalSystemMediaTransportControlsSessionManager) {
        self.clear_active_sub();

        let session = match manager.GetCurrentSession() {
            Ok(s) => s,
            Err(_) => {
                if let Ok(mut snap) = self.snapshot.lock() {
                    *snap = MediaSnapshot::default();
                }
                if let Ok(mut key) = self.last_track_key.lock() {
                    key.clear();
                }
                if let Ok(mut art) = self.last_art.lock() {
                    *art = None;
                }
                self.post_update();
                return;
            }
        };

        let ctx_props = Arc::clone(self);
        let sess_props = session.clone();
        let props_token = session
            .MediaPropertiesChanged(&TypedEventHandler::<
                GlobalSystemMediaTransportControlsSession,
                MediaPropertiesChangedEventArgs,
            >::new(move |_, _| {
                ctx_props.refresh_from_session(&sess_props);
                Ok(())
            }))
            .unwrap_or(0);

        let ctx_play = Arc::clone(self);
        let sess_play = session.clone();
        let playback_token = session
            .PlaybackInfoChanged(&TypedEventHandler::<
                GlobalSystemMediaTransportControlsSession,
                PlaybackInfoChangedEventArgs,
            >::new(move |_, _| {
                ctx_play.refresh_playback_only(&sess_play);
                Ok(())
            }))
            .unwrap_or(0);

        if let Ok(mut guard) = self.active_sub.lock() {
            *guard = Some(SessionSub {
                session: session.clone(),
                props_token,
                playback_token,
            });
        }

        self.refresh_from_session(&session);
    }

    fn refresh_playback_only(&self, session: &GlobalSystemMediaTransportControlsSession) {
        let state = read_playback_state(session);
        if let Ok(mut snap) = self.snapshot.lock() {
            if snap.state != state {
                snap.state = state;
                drop(snap);
                self.post_update();
            }
        }
    }

    fn refresh_from_session(&self, session: &GlobalSystemMediaTransportControlsSession) {
        let state = read_playback_state(session);
        let (title, artist, thumb_ref) = match session.TryGetMediaPropertiesAsync() {
            Ok(op) => match op.join() {
                Ok(props) => {
                    let title = props
                        .Title()
                        .map(|s| s.to_string_lossy())
                        .unwrap_or_default();
                    let artist = props
                        .Artist()
                        .map(|s| s.to_string_lossy())
                        .unwrap_or_default();
                    let thumb = props.Thumbnail().ok();
                    (title, artist, thumb)
                }
                Err(_) => (String::new(), String::new(), None),
            },
            Err(_) => (String::new(), String::new(), None),
        };

        let display_title = if title.trim().is_empty() {
            "Unknown Track".to_string()
        } else {
            title.trim().to_string()
        };
        let display_artist = if artist.trim().is_empty() {
            "Unknown Artist".to_string()
        } else {
            artist.trim().to_string()
        };

        let track_key = format!("{display_title}\n{display_artist}");
        let track_changed = self
            .last_track_key
            .lock()
            .map(|k| *k != track_key)
            .unwrap_or(true);

        let art = if track_changed {
            let new_art = thumb_ref.as_ref().and_then(fetch_and_dither_art);
            if let Ok(mut k) = self.last_track_key.lock() {
                *k = track_key;
            }
            if let Ok(mut a) = self.last_art.lock() {
                *a = new_art.clone();
            }
            new_art
        } else {
            self.last_art.lock().ok().and_then(|a| a.clone())
        };

        if let Ok(mut snap) = self.snapshot.lock() {
            *snap = MediaSnapshot {
                title: display_title,
                artist: display_artist,
                state,
                art,
            };
        }
        self.post_update();
    }
}

pub struct MediaHandle {
    stop_tx: Sender<()>,
    join: Option<JoinHandle<()>>,
}

impl MediaHandle {
    pub fn stop(mut self) {
        let _ = self.stop_tx.send(());
        if let Some(handle) = self.join.take() {
            let _ = handle.join();
        }
    }
}

pub fn spawn_media_listener(
    shared: Arc<Mutex<MediaSnapshot>>,
    hwnd_raw: isize,
    notify_msg: u32,
) -> MediaHandle {
    let (stop_tx, stop_rx) = mpsc::channel::<()>();

    let join = thread::Builder::new()
        .name("smtc-media".into())
        .spawn(move || {
            let hr = unsafe { RoInitialize(RO_INIT_MULTITHREADED) };
            let initialized = hr.is_ok();

            let ctx = Arc::new(MediaContext {
                snapshot: shared,
                last_track_key: Mutex::new(String::new()),
                last_art: Mutex::new(None),
                active_sub: Mutex::new(None),
                hwnd_raw,
                notify_msg,
            });

            let manager = match GlobalSystemMediaTransportControlsSessionManager::RequestAsync()
                .and_then(|op| op.join())
            {
                Ok(m) => m,
                Err(_) => {
                    if initialized {
                        unsafe {
                            RoUninitialize();
                        }
                    }
                    return;
                }
            };

            let ctx_mgr = Arc::clone(&ctx);
            let mgr_token = manager
                .CurrentSessionChanged(&TypedEventHandler::<
                    GlobalSystemMediaTransportControlsSessionManager,
                    CurrentSessionChangedEventArgs,
                >::new(move |sender, _| {
                    if let Some(mgr) = sender.as_ref() {
                        ctx_mgr.attach_session(mgr);
                    }
                    Ok(())
                }))
                .unwrap_or(0);

            // Attach current session immediately; subsequent changes are 100% event-driven.
            ctx.attach_session(&manager);

            // Block with zero CPU polling until shutdown.
            let _ = stop_rx.recv();

            ctx.clear_active_sub();
            let _ = manager.RemoveCurrentSessionChanged(mgr_token);

            if initialized {
                unsafe {
                    RoUninitialize();
                }
            }
        })
        .expect("failed to spawn SMTC media thread");

    MediaHandle {
        stop_tx,
        join: Some(join),
    }
}

fn read_playback_state(session: &GlobalSystemMediaTransportControlsSession) -> PlayState {
    match session.GetPlaybackInfo().and_then(|p| p.PlaybackStatus()) {
        Ok(GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing) => PlayState::Playing,
        Ok(GlobalSystemMediaTransportControlsSessionPlaybackStatus::Paused) => PlayState::Paused,
        Ok(GlobalSystemMediaTransportControlsSessionPlaybackStatus::Stopped) => PlayState::Stopped,
        _ => PlayState::Idle,
    }
}

fn fetch_and_dither_art(thumb_ref: &IRandomAccessStreamReference) -> Option<Vec<u8>> {
    let stream = thumb_ref.OpenReadAsync().ok()?.join().ok()?;
    let size = stream.Size().ok()?;
    if size == 0 || size > 4 * 1024 * 1024 {
        return None;
    }

    let input = stream.GetInputStreamAt(0).ok()?;
    let reader = DataReader::CreateDataReader(&input).ok()?;
    reader.SetInputStreamOptions(InputStreamOptions::ReadAhead).ok()?;
    let loaded = reader.LoadAsync(size as u32).ok()?.join().ok()?;
    if loaded == 0 {
        return None;
    }
    let mut bytes = vec![0u8; loaded as usize];
    reader.ReadBytes(&mut bytes).ok()?;

    let rgba = decode_and_scale_wic(&bytes, ART_SIZE as u32, ART_SIZE as u32)?;
    Some(dither_rgba_to_art_palette(&rgba, ART_SIZE, ART_SIZE))
}

fn decode_and_scale_wic(encoded: &[u8], out_w: u32, out_h: u32) -> Option<Vec<u8>> {
    use windows::Win32::Foundation::HGLOBAL;
    use windows::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock};

    unsafe {
        let hmem: HGLOBAL = GlobalAlloc(GMEM_MOVEABLE, encoded.len()).ok()?;
        let ptr = GlobalLock(hmem);
        if ptr.is_null() {
            return None;
        }
        std::ptr::copy_nonoverlapping(encoded.as_ptr(), ptr as *mut u8, encoded.len());
        let _ = GlobalUnlock(hmem);

        let stream = CreateStreamOnHGlobal(hmem, true).ok()?;
        let factory: IWICImagingFactory =
            CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
        let decoder = factory
            .CreateDecoderFromStream(&stream, std::ptr::null(), WICDecodeMetadataCacheOnDemand)
            .ok()?;
        let frame = decoder.GetFrame(0).ok()?;

        let scaler = factory.CreateBitmapScaler().ok()?;
        scaler
            .Initialize(&frame, out_w, out_h, WICBitmapInterpolationModeFant)
            .ok()?;

        let converter = factory.CreateFormatConverter().ok()?;
        converter
            .Initialize(
                &scaler,
                &GUID_WICPixelFormat32bppRGBA,
                WICBitmapDitherTypeNone,
                None,
                0.0,
                WICBitmapPaletteTypeCustom,
            )
            .ok()?;

        let stride = out_w * 4;
        let mut rgba = vec![0u8; (stride * out_h) as usize];
        converter
            .CopyPixels(std::ptr::null(), stride, &mut rgba)
            .ok()?;
        Some(rgba)
    }
}

/// Floyd-Steinberg error-diffusion dithering into the reserved 8-shade ramp (`248..255`).
fn dither_rgba_to_art_palette(rgba: &[u8], w: usize, h: usize) -> Vec<u8> {
    let mut lum = vec![0.0f32; w * h];
    for i in 0..(w * h) {
        let r = rgba[i * 4] as f32;
        let g = rgba[i * 4 + 1] as f32;
        let b = rgba[i * 4 + 2] as f32;
        let a = rgba[i * 4 + 3] as f32 / 255.0;
        // Blend over dark obsidian base so transparent PNG icons look crisp.
        let rr = r * a + 16.0 * (1.0 - a);
        let gg = g * a + 21.0 * (1.0 - a);
        let bb = b * a + 32.0 * (1.0 - a);
        lum[i] = (0.299 * rr + 0.587 * gg + 0.114 * bb) / 255.0;
    }

    let levels = (idx::ART_LEVELS - 1) as f32;
    let mut out = vec![idx::ART_BASE; w * h];

    for y in 0..h {
        for x in 0..w {
            let p = y * w + x;
            let old = lum[p].clamp(0.0, 1.0);
            let q_idx = (old * levels).round().clamp(0.0, levels);
            let quantized = q_idx / levels;
            out[p] = idx::ART_BASE + q_idx as u8;

            let err = old - quantized;
            if x + 1 < w {
                lum[p + 1] += err * (7.0 / 16.0);
            }
            if y + 1 < h {
                if x > 0 {
                    lum[p + w - 1] += err * (3.0 / 16.0);
                }
                lum[p + w] += err * (5.0 / 16.0);
                if x + 1 < w {
                    lum[p + w + 1] += err * (1.0 / 16.0);
                }
            }
        }
    }

    out
}
