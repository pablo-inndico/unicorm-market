//! A spot route whose trades died is restarted even though quotes tick.
use std::{
    net::TcpListener,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

use tungstenite::Message;

use crate::{BinanceSpotAdapter, SpotAdapterConfig, SpotSilenceLimits};

const QUOTE: &str = r#"{"stream":"btcusdt@bookTicker","data":{"e":"bookTicker","E":1700000000000,"s":"BTCUSDT","u":9,"b":"99.5","B":"1","a":"99.6","A":"2"}}"#;

/// Accepts one socket after another and sends quotes only, forever.
fn quote_only_server(stop: Arc<AtomicBool>) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").expect("ws listener");
    let address = listener.local_addr().unwrap();
    listener.set_nonblocking(true).unwrap();
    thread::spawn(move || {
        while !stop.load(Ordering::Acquire) {
            let Ok((stream, _)) = listener.accept() else {
                thread::sleep(Duration::from_millis(5));
                continue;
            };
            stream.set_nonblocking(false).unwrap();
            let Ok(mut socket) = tungstenite::accept(stream) else {
                continue;
            };
            let _ = socket.read();
            while !stop.load(Ordering::Acquire)
                && socket.send(Message::Text(QUOTE.to_owned())).is_ok()
            {
                thread::sleep(Duration::from_millis(20));
            }
        }
    });
    format!("ws://{address}/stream")
}

/// Runs the spot adapter against the quote-only server for at most three
/// seconds; the quotes delivered and the final status.
fn run(stream_silence: SpotSilenceLimits, wait: Duration) -> (u32, crate::AdapterStatus) {
    let stop = Arc::new(AtomicBool::new(false));
    let mut config = SpotAdapterConfig::btcusdt();
    config.endpoint = quote_only_server(Arc::clone(&stop));
    config.reconnect_limit = 1_000;
    config.reconnect_backoff = Duration::from_millis(10);
    config.stream_idle_limit = Some(Duration::from_secs(5));
    config.stream_silence = stream_silence;
    let mut adapter = BinanceSpotAdapter::start(config).unwrap();
    let until = Instant::now() + wait;
    let mut quotes = 0;
    while Instant::now() < until && adapter.status().recovery_attempts == 0 {
        if adapter.poll().unwrap().is_some() {
            quotes += 1;
        }
        thread::sleep(Duration::from_millis(2));
    }
    let status = adapter.status();
    adapter.stop();
    stop.store(true, Ordering::Release);
    (quotes, status)
}

#[test]
fn a_spot_route_with_dead_trades_is_restarted_even_though_quotes_tick() {
    let limits = SpotSilenceLimits {
        book: Some(Duration::from_secs(5)),
        trades: Some(Duration::from_millis(300)),
    };
    let (quotes, status) = run(limits, Duration::from_secs(3));
    assert!(quotes > 0, "the sibling stream never delivered");
    assert!(
        status.recovery_attempts > 0,
        "dead trades were never noticed"
    );
    assert_eq!(status.recovery_cause.as_deref(), Some("transport"));
    let detail = status.recovery_detail.unwrap_or_default();
    assert!(detail.contains("aggTrade"), "{detail}");
}

#[test]
fn without_limits_the_default_a_quiet_spot_stream_is_never_restarted() {
    assert_eq!(
        SpotAdapterConfig::btcusdt().stream_silence,
        SpotSilenceLimits::NONE
    );
    let (quotes, status) = run(SpotSilenceLimits::NONE, Duration::from_millis(700));
    assert!(quotes > 0);
    assert_eq!(status.recovery_attempts, 0);
}
