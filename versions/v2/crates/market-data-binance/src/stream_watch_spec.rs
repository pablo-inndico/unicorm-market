//! One stream of a route can die while its siblings keep the socket busy.
//! Each subscribed stream is watched on its own clock.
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
use v2_runtime_core::{InstrumentGrid, MarkPriceEvent, MarketEvent};

use super::{StreamSilenceLimits, StreamWatch};
use crate::{AdapterConfig, BinancePublicAdapter, Subscription};

const MARK: &str = r#"{"e":"markPriceUpdate","E":1700000000000,"s":"BTCUSDT","p":"101","i":"100","P":"100.5","r":"0.0001","T":1700003600000}"#;

fn mark_event() -> MarketEvent {
    MarketEvent::MarkPrice(MarkPriceEvent {
        symbol: "BTCUSDT".to_owned(),
        mark_price: 101.0,
        exchange_time_us: 1,
        received_time_us: 2,
    })
}

fn limits(trades_ms: u64, mark_ms: u64) -> StreamSilenceLimits {
    StreamSilenceLimits {
        trades: Some(Duration::from_millis(trades_ms)),
        mark_price: Some(Duration::from_millis(mark_ms)),
        ..StreamSilenceLimits::NONE
    }
}

#[test]
fn a_silent_stream_fails_while_a_sibling_keeps_delivering() {
    let start = Instant::now();
    let subscriptions = [Subscription::Trades, Subscription::MarkPrice];
    let mut watch = StreamWatch::new(&limits(300, 300), &subscriptions, "BTCUSDT", start);

    for step in 1..=3 {
        watch.observe(&mark_event(), start + Duration::from_millis(step * 100));
    }
    assert!(watch.check(start + Duration::from_millis(300)).is_ok());

    let failure = watch
        .check(start + Duration::from_millis(301))
        .expect_err("silent trades were masked by mark price");
    assert_eq!(failure.code(), 1, "silence is a transport loss");
    assert!(
        failure.detail().contains("btcusdt@aggTrade"),
        "{}",
        failure.detail()
    );
    assert!(failure.detail().contains("300 ms"), "{}", failure.detail());
}

#[test]
fn a_stream_without_a_limit_or_without_a_subscription_is_never_silent() {
    let start = Instant::now();
    let far = start + Duration::from_secs(86_400);

    let unbounded = StreamSilenceLimits::NONE;
    let all = [
        Subscription::Trades,
        Subscription::MarkPrice,
        Subscription::Liquidations,
    ];
    assert!(
        StreamWatch::new(&unbounded, &all, "BTCUSDT", start)
            .check(far)
            .is_ok()
    );

    let only_mark = [Subscription::MarkPrice];
    let mut watch = StreamWatch::new(&limits(300, 300), &only_mark, "BTCUSDT", start);
    watch.observe(&mark_event(), far);
    assert!(watch.check(far).is_ok(), "trades are not subscribed");
}

#[test]
fn the_default_configurations_keep_per_stream_limits_off() {
    assert_eq!(
        AdapterConfig::btcusdt().stream_silence,
        StreamSilenceLimits::NONE
    );
    assert_eq!(
        AdapterConfig::btcusdt_market().stream_silence,
        StreamSilenceLimits::NONE
    );
}

/// Accepts one socket after another and sends mark price only, forever.
fn mark_only_server(stop: Arc<AtomicBool>) -> String {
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
                && socket.send(Message::Text(MARK.to_owned())).is_ok()
            {
                thread::sleep(Duration::from_millis(20));
            }
        }
    });
    format!("ws://{address}/market/stream")
}

#[test]
fn a_market_route_with_dead_trades_is_restarted_even_though_mark_price_ticks() {
    let stop = Arc::new(AtomicBool::new(false));
    let mut config = AdapterConfig::btcusdt_market();
    config.endpoint = mark_only_server(Arc::clone(&stop));
    config.known_grid = Some(InstrumentGrid::decimal_atoms());
    config.reconnect_limit = 1_000;
    config.reconnect_backoff = Duration::from_millis(10);
    config.stream_idle_limit = Some(Duration::from_secs(5));
    config.stream_silence = limits(300, 5_000);
    let mut adapter = BinancePublicAdapter::start(config).unwrap();

    let until = Instant::now() + Duration::from_secs(3);
    let mut marks = 0;
    while Instant::now() < until && adapter.status().recovery_attempts == 0 {
        if adapter.poll().unwrap().is_some() {
            marks += 1;
        }
        thread::sleep(Duration::from_millis(2));
    }
    let status = adapter.status();
    adapter.stop();
    stop.store(true, Ordering::Release);

    assert!(marks > 0, "the sibling stream never delivered");
    assert!(
        status.recovery_attempts > 0,
        "dead trades were never noticed"
    );
    assert_eq!(status.recovery_cause.as_deref(), Some("transport"));
    let detail = status.recovery_detail.unwrap_or_default();
    assert!(detail.contains("aggTrade"), "{detail}");
}
