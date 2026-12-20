use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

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
            vec!["NVDA".into(), "VOOG".into(), "MSFT".into(), "ACN".into()]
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
    pub updated_at: Option<Instant>,
}

impl Default for TickerSnapshot {
    fn default() -> Self {
        Self {
            quotes: default_mock_quotes(&[
                "NVDA".into(),
                "VOOG".into(),
                "MSFT".into(),
                "ACN".into(),
            ]),
            is_live: false,
            status: "INIT".into(),
            updated_hhmm: "--:--".into(),
            updated_at: None,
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
            #[cfg(windows)]
            let tls_cfg = ureq::tls::TlsConfig::builder()
                .provider(ureq::tls::TlsProvider::NativeTls)
                .build();
            #[cfg(not(windows))]
            let tls_cfg = ureq::tls::TlsConfig::builder()
                .provider(ureq::tls::TlsProvider::Rustls)
                .build();
            let agent: ureq::Agent = ureq::Agent::config_builder()
                .tls_config(tls_cfg)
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
                            updated_at: Some(Instant::now()),
                        },
                        _ => {
                            step_mock(&mut mock_state, tick_count);
                            TickerSnapshot {
                                quotes: mock_state.clone(),
                                is_live: false,
                                status: "OFFLINE".into(),
                                updated_hhmm: local_hhmm(),
                                updated_at: Some(Instant::now()),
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
                            updated_at: Some(Instant::now()),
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
                let safe_interval = config.poll_interval.max(Duration::from_secs(10));
                match stop_rx.recv_timeout(safe_interval) {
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
                "VOOG" => (362.40, 0.72),
                "MSFT" => (428.50, 0.48),
                "ACN" => (356.20, -0.34),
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
    if url.contains("{symbol}") {
        let mut out = Vec::new();
        for sym in symbols.iter().take(4) {
            let encoded = sym.replace('^', "%5E").replace(' ', "");
            let target = url.replace("{symbol}", &encoded);
            if let Ok(mut quotes) = fetch_url_quotes(agent, &target, symbols)
                && let Some(q) = quotes.drain(..).next()
            {
                out.push(q);
            }
        }
        return if out.is_empty() {
            Err("No quotes returned".into())
        } else {
            Ok(out)
        };
    }
    fetch_url_quotes(agent, url, symbols)
}

fn fetch_url_quotes(
    agent: &ureq::Agent,
    url: &str,
    symbols: &[String],
) -> Result<Vec<Quote>, String> {
    let mut resp = agent
        .get(url)
        .header("User-Agent", "Mozilla/5.0")
        .call()
        .map_err(|e| e.to_string())?;
    let body = resp.body_mut().read_to_string().map_err(|e| e.to_string())?;
    if body.len() > 512 * 1024 {
        return Err("Response too large".into());
    }
    let json: Value = serde_json::from_str(&body).map_err(|e| e.to_string())?;
    Ok(parse_quotes_json(&json, symbols))
}

fn parse_quotes_json(json: &Value, symbols: &[String]) -> Vec<Quote> {
    // Yahoo Finance v8 chart endpoint: chart.result[0].meta
    if let Some(results) = json
        .get("chart")
        .and_then(|c| c.get("result"))
        .and_then(|r| r.as_array())
    {
        let mut out = Vec::new();
        for item in results.iter().take(4) {
            if let Some(meta) = item.get("meta") {
                let sym = meta
                    .get("symbol")
                    .and_then(|v| v.as_str())
                    .unwrap_or("?")
                    .to_ascii_uppercase();
                let price = meta
                    .get("regularMarketPrice")
                    .and_then(|v| v.as_f64())
                    .unwrap_or(0.0);
                let prev = meta
                    .get("previousClose")
                    .or_else(|| meta.get("chartPreviousClose"))
                    .and_then(|v| v.as_f64())
                    .unwrap_or(0.0);
                let change = if prev.is_finite() && prev > 0.0 {
                    (price - prev) / prev * 100.0
                } else {
                    0.0
                };
                if price.is_finite() && price > 0.0 && change.is_finite() {
                    out.push(Quote {
                        symbol: sym,
                        price,
                        change_pct: change,
                    });
                }
            }
        }
        return out;
    }

    // Yahoo Finance v7 quote endpoint: quoteResponse.result[]
    if let Some(results) = json
        .get("quoteResponse")
        .and_then(|q| q.get("result"))
        .and_then(|r| r.as_array())
    {
        let mut out = Vec::new();
        for item in results.iter().take(4) {
            let sym = item
                .get("symbol")
                .and_then(|v| v.as_str())
                .unwrap_or("?")
                .to_ascii_uppercase();
            let price = item
                .get("regularMarketPrice")
                .and_then(|v| v.as_f64())
                .unwrap_or(0.0);
            let change = item
                .get("regularMarketChangePercent")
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
        return out;
    }

    let mut out = Vec::new();

    if let Some(arr) = json.get("symbols").and_then(|v| v.as_array()) {
        for item in arr.iter().take(4) {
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
        return out;
    }

    if let Some(map) = json.as_object() {
        for sym in symbols.iter().take(4) {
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

    out
}

#[cfg(windows)]
pub fn local_time_hms() -> Option<(u32, u32, u32, u32)> {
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
        Some((
            st.w_hour as u32,
            st.w_minute as u32,
            st.w_second as u32,
            st.w_milliseconds as u32,
        ))
    } else {
        None
    }
}

#[cfg(unix)]
pub fn local_time_hms() -> Option<(u32, u32, u32, u32)> {
    let dur = SystemTime::now().duration_since(UNIX_EPOCH).ok()?;
    let now = dur.as_secs() as libc::time_t;
    let millis = dur.subsec_millis();
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    let ok = unsafe { !libc::localtime_r(&now, &mut tm).is_null() };
    if ok {
        Some((
            tm.tm_hour.clamp(0, 23) as u32,
            tm.tm_min.clamp(0, 59) as u32,
            tm.tm_sec.clamp(0, 59) as u32,
            millis,
        ))
    } else {
        None
    }
}

#[cfg(not(any(windows, unix)))]
pub fn local_time_hms() -> Option<(u32, u32, u32, u32)> {
    None
}

/// Returns local seconds since midnight in `[0.0, 86400.0)` for time-of-day palette linking.
pub fn local_secs_since_midnight() -> f32 {
    if let Some((h, m, s, ms)) = local_time_hms() {
        (h * 3600 + m * 60 + s) as f32 + ms as f32 / 1000.0
    } else {
        let dur = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default();
        (dur.as_secs() % 86_400) as f32 + dur.subsec_millis() as f32 / 1000.0
    }
}

fn local_hhmm() -> String {
    if let Some((h, m, _, _)) = local_time_hms() {
        format!("{:02}:{:02}", h, m)
    } else {
        utc_hhmm()
    }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_yahoo_v8_chart_json() {
        let raw = r#"{
            "chart": {
                "result": [{
                    "meta": {
                        "symbol": "AAPL",
                        "regularMarketPrice": 220.0,
                        "chartPreviousClose": 200.0
                    }
                }]
            }
        }"#;
        let json: Value = serde_json::from_str(raw).unwrap();
        let quotes = parse_quotes_json(&json, &["AAPL".into()]);
        assert_eq!(quotes.len(), 1);
        assert_eq!(quotes[0].symbol, "AAPL");
        assert!((quotes[0].price - 220.0).abs() < 1e-6);
        assert!((quotes[0].change_pct - 10.0).abs() < 1e-6);
    }

    #[test]
    fn parses_yahoo_v7_quote_json() {
        let raw = r#"{
            "quoteResponse": {
                "result": [
                    { "symbol": "MSFT", "regularMarketPrice": 415.5, "regularMarketChangePercent": -1.25 },
                    { "symbol": "^NSEI", "regularMarketPrice": 24500.0, "regularMarketChangePercent": 0.8 }
                ]
            }
        }"#;
        let json: Value = serde_json::from_str(raw).unwrap();
        let quotes = parse_quotes_json(&json, &[]);
        assert_eq!(quotes.len(), 2);
        assert_eq!(quotes[0].symbol, "MSFT");
        assert!((quotes[0].change_pct + 1.25).abs() < 1e-6);
        assert_eq!(quotes[1].symbol, "^NSEI");
    }
}
