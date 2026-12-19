# Live Wallpaper (CPU / GDI / 8-bit Palette Cycling)

Ultra-low-overhead Windows live wallpaper written in Rust using pure CPU rendering, an 8-bit indexed framebuffer (`SetDIBitsToDevice`), and Mark Ferrari-style palette cycling at a capped **10 FPS**. No Direct3D, Vulkan, OpenGL, WebGPU, or browser runtime—keeps discrete GPUs asleep.

Supports:
- **Windows 11 24H2+ (Build 26100+):** layered child of `Progman` placed directly behind `SHELLDLL_DefView`.
- **Windows 10 / 11 pre-24H2:** classic sibling `WorkerW` behind `SHELLDLL_DefView`.
- **Linux / Wayland:** pure-CPU double-buffered `wl_shm` (`Xrgb8888`) via `wlr-layer-shell` (`Layer::Background`, empty input region) for Sway, Hyprland, River, Niri, Wayfire, Labwc, and other wlroots-compatible compositors, plus `xdg-shell` for `--windowed` preview.

## Build & Run (Windows)

```powershell
cargo build --release
# Or, if building with the MinGW GNU toolchain instead of MSVC:
# cargo +stable-x86_64-pc-windows-gnu build --release
.\target\release\live_wallpaper.exe
```

## Build & Run (Linux / Wayland)

```bash
cargo build --release
./target/release/live_wallpaper
# Or preview in a regular xdg-shell window:
./target/release/live_wallpaper --windowed
```

Wayland notes:
- Uses `zwlr_layer_shell_v1` on `Layer::Background` with `exclusive_zone(-1)`, `KeyboardInteractivity::None`, and an empty input region so mouse/keyboard events pass straight through to your desktop.
- Renders pure-CPU via double-buffered `wl_shm` (`Xrgb8888`) using `memfd_create` and `surface.damage_buffer` — no GPU/EGL/Vulkan/OpenGL context created.
- Media pane uses event-driven MPRIS2 via `playerctl --follow` if installed (gracefully stays idle otherwise), with album art decoded in pure Rust.
- Config file path follows XDG: `$XDG_CONFIG_HOME/FerrariLiveWallpaper/config.json` (or `~/.config/FerrariLiveWallpaper/config.json`).
- Non-ASCII Unicode in the media pane uses a built-in ASCII fallback mapping on Linux (no fontconfig/freetype dependency).
- Exit cleanly with **Ctrl+C** or `SIGTERM`.

Optional flags:

- `--windowed` — preview in a regular window instead of attaching behind desktop icons.
- `--settings` — open the Customize / Settings UI immediately on launch.
- `--monitor <n>` — target monitor index (default: `0`).
- `--scene <preset>` — `dusk_lake`, `aurora_fjord`, `sunset_mesa`, or `rainy_neon`.
- `--image <path>` — load a custom PNG/JPG/BMP/WebP/GIF image (quantized to 8-bit 6×8×5 palette) **or** an original Mark Ferrari Canvas Cycle `.json` scene with authentic palette cycling.
- `--fps <4..15>` — animation frame cap (default: `10`).
- `--ticker-url <url>` — REST JSON endpoint for market quotes.
- `--ticker-interval <secs>` — polling interval in seconds (default: `20`, clamped `10..=300`).
- `--symbols BTC,ETH,NIFTY` — comma-separated symbols to display (up to 3 rows).

## Customizing (Native Win32 Settings UI)

Open the built-in zero-GPU **Customize** window any time via:

- **Left-click** or **double-click** the system tray icon
- **Right-click** tray icon → **Customize / Settings...** (also quick **Pause Animation** & **Next Scene**)
- **Ctrl + Alt + S** global hotkey
- Launching `live_wallpaper.exe --settings` (or running the exe again while already active)

Features:
- **Interactive Layout Preview:** Drag the `TICKER` or `MEDIA` boxes inside the 16:9 canvas to reposition live on your desktop (with gentle magnetic edge snapping), or click `TL` / `TR` / `BL` / `BR`.
- **Background & Speed:** Switch between 4 animated Mark Ferrari-inspired presets (`Dusk Lake`, `Aurora Fjord`, `Sunset Mesa`, `Midnight Rain`), or load any **original Mark Ferrari Canvas Cycle `.json`** (authentic per-range palette cycling, crisp nearest-neighbor cover-fit) or PNG/JPG/BMP/WebP/GIF image via **Browse Image...** (copyrighted Mark Ferrari art files are not bundled in this repo). Adjust FPS (`4..15`) and cycle speed (`0.5x..3.0x`), switch monitor, or pause animation for 0% idle CPU.
- **Unicode / Cyrillic Support:** Pure-ASCII strings use the built-in crisp 5×7 pixel font; Cyrillic, Greek, accented Latin, CJK, and other Unicode track titles/artists automatically render via pure-CPU Win32 GDI (`Segoe UI`) onto the indexed framebuffer.
- **Pane Visibility & Scale:** Toggle Ticker, Media, and 64×64 album art; set `Auto`, `1x`, `2x`, or `3x` scale.
- **Live Ticker Reconfiguration:** Change REST URL, symbols, and polling interval instantly without restarting.
- **Bulletproof Persistence:** Settings save atomically (temp write + `sync_all` + rename) to `%APPDATA%\FerrariLiveWallpaper\config.json` with strict bounds clamping on load. Single-instance guard prevents duplicate wallpapers, and `TaskbarCreated` / `WM_DISPLAYCHANGE` automatically re-attach after Explorer restarts or resolution changes.

## Configuring the Ticker Endpoint

By default (no URL set or offline), the ticker pane shows drifting `MOCK` quotes and falls back gracefully if a request fails.

Set the endpoint via CLI flag or environment variable:

```powershell
$env:LIVE_WALLPAPER_TICKER_URL = "https://api.coingecko.com/api/v3/simple/price?ids=bitcoin,ethereum&vs_currencies=usd&include_24hr_change=true"
$env:LIVE_WALLPAPER_TICKER_INTERVAL = "20"
.\target\release\live_wallpaper.exe
```

Supported JSON shapes:

1. Array format: `{ "symbols": [{ "symbol": "BTC", "price": 94250.0, "change_pct": 2.41 }] }`
2. CoinGecko simple price format: `{ "bitcoin": { "usd": 94250.0, "usd_24h_change": 2.41 } }`
3. Flat symbol map: `{ "BTC": { "price": 94250.0, "change_pct": 2.41 } }`
4. Yahoo Finance v8 chart (lightweight, supports `{symbol}` placeholder):
   - Single symbol: `https://query1.finance.yahoo.com/v8/finance/chart/AAPL?interval=1d&range=1d`
   - Multi-symbol (up to 3 from `--symbols`): `https://query1.finance.yahoo.com/v8/finance/chart/{symbol}?interval=1d&range=1d`
5. Yahoo Finance v7 quote: `https://query1.finance.yahoo.com/v7/finance/quote?symbols=AAPL,MSFT,^NSEI`

To change defaults in code, edit `AppConfig::default()` in `src/config.rs`.

## Exiting Cleanly

Stop the wallpaper with any of the following (all close Settings, join/cancel background threads, remove the tray icon, unregister hotkeys, and repaint the desktop):

- **Ctrl + C** in the launching terminal
- **Ctrl + Alt + Q** global hotkey
- **System tray icon** — right-click -> **Exit Wallpaper**
- **Exit** button inside the Customize window
