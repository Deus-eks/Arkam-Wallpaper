#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod config;
mod font;
mod media;
mod palette;
mod render;
#[cfg(windows)]
mod settings;
mod ticker;
#[cfg(windows)]
mod wallpaper;
#[cfg(not(windows))]
mod wayland;

use config::{AppConfig, ScenePreset, parse_symbols, parse_time_of_day, sanitize_url};

fn main() {
    let mut windowed = false;
    let mut open_settings = false;
    let mut config = AppConfig::load();

    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--windowed" => windowed = true,
            "--settings" => open_settings = true,
            "--monitor" => {
                if let Some(val) = args.next()
                    && let Ok(n) = val.parse::<usize>()
                {
                    config.monitor_index = n;
                }
            }
            "--scene" => {
                if let Some(val) = args.next() {
                    config.scene = ScenePreset::from_str_lossy(&val);
                }
            }
            "--image" => {
                if let Some(val) = args.next() {
                    config.custom_bg_path = Some(val);
                    config.scene = ScenePreset::CustomImage;
                }
            }
            "--fps" => {
                if let Some(val) = args.next()
                    && let Ok(fps) = val.parse::<u32>()
                {
                    config.fps = fps;
                }
            }
            "--ticker-url" => {
                if let Some(url) = args.next() {
                    config.ticker_url = sanitize_url(&url);
                }
            }
            "--ticker-interval" => {
                if let Some(val) = args.next()
                    && let Ok(secs) = val.parse::<u64>()
                {
                    config.ticker_interval_secs = secs;
                }
            }
            "--symbols" => {
                if let Some(val) = args.next() {
                    config.ticker_symbols = parse_symbols(&val);
                }
            }
            "--time" => {
                if let Some(val) = args.next() {
                    if let Some(secs) = parse_time_of_day(&val) {
                        config.time_of_day = true;
                        config.time_override_secs = Some(secs);
                    } else {
                        eprintln!("Invalid --time value (expected HH:MM): {val}");
                    }
                }
            }
            "--no-tod" => {
                config.time_of_day = false;
            }
            "--help" | "-h" => {
                println!(
                    "live_wallpaper [--windowed] [--settings] [--monitor N] [--scene dusk_lake|aurora_fjord|sunset_mesa|rainy_neon] [--image PATH] [--fps 4..15] [--time HH:MM] [--no-tod] [--ticker-url URL] [--ticker-interval SECS] [--symbols BTC,ETH,NIFTY]"
                );
                return;
            }
            other => {
                eprintln!("Unknown argument: {other}");
            }
        }
    }

    #[cfg(windows)]
    let res = wallpaper::run(windowed, open_settings, config);
    #[cfg(not(windows))]
    let res = wayland::run(windowed, open_settings, config);

    if let Err(err) = res {
        eprintln!("Error: {err}");
        std::process::exit(1);
    }
}
