use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::Value;

use crate::config::{AppConfig, sanitize_url};

#[derive(Clone, Debug)]
pub struct TickerConfig {
    /// Optional REST endpoint returning JSON quotes.
    pub endpoint: Option<String>,
    /// Polling frequency (recommended 15-30 seconds).
    pub poll_interval: Duration,
    /// HTTP timeout per poll.
    pub request_timeout: Duration,
    /// Symbols displayed in the pane (e.g., BTC, ETH, NIFTY).
    pub symbols: Vec<String>,
}

impl TickerConfig {
    pub fn from_app_config(cfg: &AppConfig) -> Self {
        let clean_url = sanitize_url(&cfg.ticker_url);
        let endpoint = if clean_url.is_empty() {
            None
        } else {
            Some(clean_url)
        };
        let symbols = if cfg.ticker_symbols.is_empty() {
            vec!["BTC".into(), "ETH".into(), "NIFTY".into()]
        } else {
            cfg.ticker_symbols.clone()
        };
        Self {
            endpoint,
            poll_interval: cfg.ticker_poll_duration(),
            request_timeout: Duration::from_secs(4),
            symbols,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Quote {
    pub symbol: String,
    pub price: f64,
    pub change_pct: f64,
}

#[derive(Clone, Debug)]
pub struct TickerSnapshot {
    pub quotes: Vec<Quote>,
    pub is_live: bool,
    pub status: String,
    pub updated_hhmm: String,
}

impl Default for TickerSnapshot {
    fn default() -> Self {
        Self {
            quotes: default_mock_quotes(&["BTC".into(), "ETH".into(), "NIFTY".into()]),
            is_live: false,
            status: "INIT".into(),
            updated_hhmm: "--:--".into(),
        }
    }
}

pub struct TickerHandle {
    stop_tx: Sender<()>,
    join: Option<JoinHandle<()>>,
}

impl TickerHandle {
    /// Instant non-blocking cancellation for live Settings UI updates and exit.
    /// The generation guard ensures stale in-flight responses are discarded.
    pub fn stop_nonblocking(self) {
        let _ = self.stop_tx.send(());
        drop(self.join);
    }
}

pub fn spawn_ticker(
    config: TickerConfig,
    shared: Arc<Mutex<TickerSnapshot>>,
    active_gen: Arc<AtomicU64>,
    notify: impl Fn() + Send + 'static,
) -> TickerHandle {
    let my_gen = active_gen.fetch_add(1, Ordering::AcqRel) + 1;
    let (stop_tx, stop_rx) = mpsc::channel::<()>();

    let join = thread::Builder::new()
        .name("ticker-poll".into())
        .spawn(move || {
            let agent: ureq::Agent = ureq::Agent::config_builder()
                .timeout_global(Some(config.request_timeout))
                .build()
                .into();

            let mut mock_state = default_mock_quotes(&config.symbols);
            let mut tick_count: u64 = 0;

            loop {
                if active_gen.load(Ordering::Acquire) != my_gen {
                    break;
                }

                let snapshot = match &config.endpoint {
                    Some(url) => match fetch_quotes(&agent, url, &config.symbols) {
                        Ok(quotes) if !quotes.is_empty() => TickerSnapshot {
                            quotes,
                            is_live: true,
                            status: "LIVE".into(),
                            updated_hhmm: local_hhmm(),
                        },
                        _ => {
                            step_mock(&mut mock_state, tick_count);
                            TickerSnapshot {
                                quotes: mock_state.clone(),
                                is_live: false,
                                status: "OFFLINE".into(),
                                updated_hhmm: local_hhmm(),
                            }
                        }
                    },
                    None => {
                        step_mock(&mut mock_state, tick_count);
                        TickerSnapshot {
                            quotes: mock_state.clone(),
                            is_live: false,
                            status: "MOCK".into(),
                            updated_hhmm: local_hhmm(),
                        }
                    }
                };

                // Re-check generation after blocking HTTP call so stale data never overwrites new config.
                if active_gen.load(Ordering::Acquire) != my_gen {
                    break;
                }

                if let Ok(mut guard) = shared.lock() {
                    *guard = snapshot;
                }
                notify();

                tick_count = tick_count.wrapping_add(1);
                match stop_rx.recv_timeout(config.poll_interval) {
                    Ok(()) | Err(RecvTimeoutError::Disconnected) => break,
                    Err(RecvTimeoutError::Timeout) => {}
                }
            }
        })
        .ok();

    TickerHandle { stop_tx, join }
}

fn default_mock_quotes(symbols: &[String]) -> Vec<Quote> {
    symbols
        .iter()
        .enumerate()
        .map(|(i, sym)| {
            let (price, chg) = match sym.to_ascii_uppercase().as_str() {
                "BTC" | "BTCUSDT" => (94250.0, 2.41),
                "ETH" | "ETHUSDT" => (3180.50, -0.84),
                "NIFTY" | "NIFTY50" => (24312.80, 0.62),
                "SOL" => (188.40, 4.12),
                "NVDA" => (138.90, 1.35),
                "AAPL" => (229.10, -0.22),
                "SENSEX" => (79840.25, 0.55),
                _ => (100.0 + i as f64 * 42.5, 0.15 * (i as f64 + 1.0)),
            };
            Quote {
                symbol: sym.to_ascii_uppercase(),
                price,
                change_pct: chg,
            }
        })
        .collect()
}

fn step_mock(quotes: &mut [Quote], tick: u64) {
    if tick == 0 {
        return;
    }
    for (i, q) in quotes.iter_mut().enumerate() {
        let phase = (tick as f64 * 0.87 + i as f64 * 2.13).sin();
        let delta_pct = phase * 0.28;
        q.price = (q.price * (1.0 + delta_pct / 100.0)).max(0.01);
        q.change_pct = (q.change_pct + phase * 0.14).clamp(-9.99, 9.99);
    }
}

fn fetch_quotes(agent: &ureq::Agent, url: &str, symbols: &[String]) -> Result<Vec<Quote>, String> {
    let mut resp = agent.get(url).call().map_err(|e| e.to_string())?;
    let body = resp.body_mut().read_to_string().map_err(|e| e.to_string())?;
    if body.len() > 512 * 1024 {
        return Err("Response too large".into());
    }
    let json: Value = serde_json::from_str(&body).map_err(|e| e.to_string())?;
    let mut out = Vec::new();

    if let Some(arr) = json.get("symbols").and_then(|v| v.as_array()) {
        for item in arr.iter().take(3) {
            let sym = item
                .get("symbol")
                .and_then(|v| v.as_str())
                .unwrap_or("?")
                .to_ascii_uppercase();
            let price = item.get("price").and_then(|v| v.as_f64()).unwrap_or(0.0);
            let change = item
                .get("change_pct")
                .or_else(|| item.get("change"))
                .and_then(|v| v.as_f64())
                .unwrap_or(0.0);
            if price.is_finite() && price > 0.0 && change.is_finite() {
                out.push(Quote {
                    symbol: sym,
                    price,
                    change_pct: change,
                });
            }
        }
        return Ok(out);
    }

    if let Some(map) = json.as_object() {
        for sym in symbols.iter().take(3) {
            let upper = sym.to_ascii_uppercase();
            let lookup = match upper.as_str() {
                "BTC" => &["BTC", "btc", "bitcoin", "BTCUSDT"][..],
                "ETH" => &["ETH", "eth", "ethereum", "ETHUSDT"][..],
                "SOL" => &["SOL", "sol", "solana", "SOLUSDT"][..],
                "NIFTY" => &["NIFTY", "nifty", "NIFTY50", "^NSEI"][..],
                _ => &[][..],
            };

            let entry = map
                .get(sym)
                .or_else(|| map.get(&upper))
                .or_else(|| lookup.iter().find_map(|k| map.get(*k)));

            if let Some(obj) = entry {
                let price = obj
                    .get("price")
                    .or_else(|| obj.get("usd"))
                    .or_else(|| obj.get("inr"))
                    .and_then(|v| v.as_f64())
                    .or_else(|| obj.as_f64())
                    .unwrap_or(0.0);
                let change = obj
                    .get("change_pct")
                    .or_else(|| obj.get("usd_24h_change"))
                    .or_else(|| obj.get("inr_24h_change"))
                    .or_else(|| obj.get("change"))
                    .and_then(|v| v.as_f64())
                    .unwrap_or(0.0);
                if price.is_finite() && price > 0.0 && change.is_finite() {
                    out.push(Quote {
                        symbol: upper,
                        price,
                        change_pct: change,
                    });
                }
            }
        }
    }

    Ok(out)
}

#[cfg(windows)]
fn local_hhmm() -> String {
    #[repr(C)]
    #[derive(Default)]
    struct SystemTimeWin {
        w_year: u16,
        w_month: u16,
        w_day_of_week: u16,
        w_day: u16,
        w_hour: u16,
        w_minute: u16,
        w_second: u16,
        w_milliseconds: u16,
    }
    unsafe extern "system" {
        fn GetLocalTime(lp_system_time: *mut SystemTimeWin);
    }
    let mut st = SystemTimeWin::default();
    unsafe {
        GetLocalTime(&mut st);
    }
    if st.w_year > 0 {
        format!("{:02}:{:02}", st.w_hour, st.w_minute)
    } else {
        utc_hhmm()
    }
}

#[cfg(unix)]
fn local_hhmm() -> String {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as libc::time_t)
        .unwrap_or(0);
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    let ok = unsafe { !libc::localtime_r(&now, &mut tm).is_null() };
    if ok {
        format!("{:02}:{:02}", tm.tm_hour, tm.tm_min)
    } else {
        utc_hhmm()
    }
}

#[cfg(not(any(windows, unix)))]
fn local_hhmm() -> String {
    utc_hhmm()
}

fn utc_hhmm() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let h = (secs / 3600) % 24;
    let m = (secs / 60) % 60;
    format!("{:02}:{:02}", h, m)
}
