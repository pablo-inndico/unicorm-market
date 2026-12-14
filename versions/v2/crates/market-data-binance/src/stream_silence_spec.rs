//! Regressions for silent market and spot routes.
//!
//! In the 2026-12-08 calendar-v3 capture a depth transport fault at
//! 21:12:36 UTC left the futures market and spot sockets half-open:
//! ESTABLISHED, with no bytes in either direction. Neither route had an idle
//! bound, so both reported STREAMING for over an hour while aggregate
//! trades, mark price and spot quotes never arrived again.
use std::{
    net::TcpListener,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

use super::{http_server, silent_websocket_server};
use crate::{
    AdapterConfig, BinancePublicAdapter, BinanceSpotAdapter, SpotAdapterConfig, Subscription,
};

#[test]
fn the_market_route_bounds_silence_because_mark_price_ticks_every_second() {
    let config = AdapterConfig::btcusdt_market();
    assert!(config.subscriptions.contains(&Subscription::MarkPrice));
    let idle = config
        .stream_idle_limit
        .expect("a route carrying markPrice@1s must have an idle bound");
    assert!(
        idle >= Duration::from_secs(5),
        "too tight for a 1 s cadence"
    );
    assert!(
        idle <= Duration::from_secs(15),
        "silence must be detected promptly"
    );
}

#[test]
fn a_silent_market_stream_fails_as_a_transport_loss_within_its_idle_bound() {
    let stop = Arc::new(AtomicBool::new(false));
    let accepted = Arc::new(Mutex::new(0));
    let http = http_server(false, Arc::clone(&stop));
    let ws = silent_websocket_server(Arc::clone(&stop), Arc::clone(&accepted));
    let mut config = AdapterConfig::btcusdt_market();
    config.endpoint = ws.replace("/public/", "/market/");
    config.exchange_info_endpoint = format!("{http}/fapi/v1/exchangeInfo");
    config.reconnect_limit = 2;
    config.reconnect_backoff = Duration::from_millis(10);
    config.stream_idle_limit = Some(Duration::from_millis(300));
    config.transport_timeout = Duration::from_millis(300);
    let mut adapter = BinancePublicAdapter::start(config).unwrap();

    let until = Instant::now() + Duration::from_secs(3);
    while Instant::now() < until && adapter.status().recovery_attempts == 0 {
        let _ = adapter.poll();
        thread::sleep(Duration::from_millis(5));
    }
    let status = adapter.status();
    adapter.stop();
    stop.store(true, Ordering::Release);

    assert!(
        status.recovery_attempts > 0,
        "a silent market stream was never recovered: {status:?}"
    );
    assert_eq!(status.recovery_cause.as_deref(), Some("transport"));
}

#[test]
fn the_spot_route_has_an_idle_bound() {
    let idle = SpotAdapterConfig::btcusdt()
        .stream_idle_limit
        .expect("bookTicker on a liquid pair is never silent for long");
    assert!(idle <= Duration::from_secs(15));
}

#[test]
fn a_silent_spot_stream_reconnects_within_its_idle_bound() {
    let stop = Arc::new(AtomicBool::new(false));
    let accepted = Arc::new(Mutex::new(0));
    let ws = silent_websocket_server(Arc::clone(&stop), Arc::clone(&accepted));
    let mut config = SpotAdapterConfig::btcusdt();
    config.endpoint = ws.replace("/public/stream", "/stream");
    config.reconnect_limit = 2;
    config.reconnect_backoff = Duration::from_millis(10);
    config.stream_idle_limit = Some(Duration::from_millis(300));
    let mut adapter = BinanceSpotAdapter::start(config).unwrap();

    let until = Instant::now() + Duration::from_secs(3);
    while Instant::now() < until && adapter.status().reconnects == 0 {
        let _ = adapter.poll();
        thread::sleep(Duration::from_millis(5));
    }
    let reconnects = adapter.status().reconnects;
    let connections = *accepted.lock().unwrap();
    drop(adapter);
    stop.store(true, Ordering::Release);

    assert!(reconnects > 0, "a silent spot stream was never abandoned");
    assert!(connections >= 1);
}

#[test]
fn an_unanswered_spot_handshake_does_not_block_forever() {
    let listener = TcpListener::bind("127.0.0.1:0").expect("mute listener");
    let mut config = SpotAdapterConfig::btcusdt();
    config.endpoint = format!("ws://{}/stream", listener.local_addr().unwrap());
    config.reconnect_limit = 2;
    config.reconnect_backoff = Duration::from_millis(10);
    config.stream_idle_limit = Some(Duration::from_millis(300));
    let mut adapter = BinanceSpotAdapter::start(config).unwrap();

    let until = Instant::now() + Duration::from_secs(3);
    while Instant::now() < until && adapter.status().reconnects == 0 {
        let _ = adapter.poll();
        thread::sleep(Duration::from_millis(5));
    }
    let reconnects = adapter.status().reconnects;
    drop(adapter);
    drop(listener);

    assert!(
        reconnects > 0,
        "an unanswered spot handshake blocked the worker"
    );
}

#[path = "recovery_detail_spec.rs"]
mod recovery_detail;
