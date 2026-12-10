//! Every route says why it recovered, and spot keeps its retry budget while
//! it keeps bootstrapping.
//!
//! Before this, spot failures were counted but their cause was dropped, and a
//! spot stream that failed nine times over a whole capture retired for good,
//! even if every failure came after hours of healthy streaming.
use std::{
    net::TcpListener,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

use tungstenite::Message;

use super::super::http_server;
use crate::{
    AdapterConfig, AdapterStatus, BinancePublicAdapter, BinanceSpotAdapter, SpotAdapterConfig,
};

const TRADE: &str =
    r#"{"e":"aggTrade","E":1700000000000,"s":"BTCUSDT","a":4,"p":"99.5","q":"1","m":true}"#;

fn wait<F: FnMut() -> AdapterStatus>(
    mut status: F,
    done: impl Fn(&AdapterStatus) -> bool,
) -> AdapterStatus {
    let until = Instant::now() + Duration::from_secs(3);
    loop {
        let value = status();
        if done(&value) || Instant::now() >= until {
            return value;
        }
        thread::sleep(Duration::from_millis(5));
    }
}

fn spot_config(endpoint: String) -> SpotAdapterConfig {
    let mut config = SpotAdapterConfig::btcusdt();
    config.endpoint = endpoint;
    config.reconnect_limit = 1;
    config.reconnect_backoff = Duration::from_millis(10);
    config.stream_idle_limit = Some(Duration::from_millis(300));
    config
}

#[test]
fn an_unanswered_spot_handshake_records_its_cause_and_detail() {
    let listener = TcpListener::bind("127.0.0.1:0").expect("mute listener");
    let config = spot_config(format!("ws://{}/stream", listener.local_addr().unwrap()));
    let mut adapter = BinanceSpotAdapter::start(config).unwrap();
    let status = wait(
        || {
            let _ = adapter.poll();
            adapter.status()
        },
        |s| s.recovery_attempts > 0,
    );
    drop(adapter);
    drop(listener);

    assert!(
        status.recovery_attempts > 0,
        "spot never counted a recovery: {status:?}"
    );
    assert_eq!(status.recovery_cause.as_deref(), Some("transport"));
    let detail = status.recovery_detail.expect("spot recovery must say why");
    assert!(detail.contains("handshake"), "unexpected detail: {detail}");
}

#[test]
fn an_unanswered_market_handshake_records_its_detail() {
    let stop = Arc::new(AtomicBool::new(false));
    let http = http_server(false, Arc::clone(&stop));
    let listener = TcpListener::bind("127.0.0.1:0").expect("mute listener");
    let mut config = AdapterConfig::btcusdt_market();
    config.endpoint = format!("ws://{}/market/stream", listener.local_addr().unwrap());
    config.exchange_info_endpoint = format!("{http}/fapi/v1/exchangeInfo");
    config.reconnect_limit = 1;
    config.reconnect_backoff = Duration::from_millis(10);
    config.stream_idle_limit = Some(Duration::from_millis(300));
    config.transport_timeout = Duration::from_millis(300);
    let mut adapter = BinancePublicAdapter::start(config).unwrap();
    let status = wait(
        || {
            let _ = adapter.poll();
            adapter.status()
        },
        |s| s.recovery_attempts > 0,
    );
    adapter.stop();
    stop.store(true, Ordering::Release);
    drop(listener);

    assert_eq!(status.recovery_cause.as_deref(), Some("transport"));
    let detail = status
        .recovery_detail
        .expect("market recovery must say why");
    assert!(detail.contains("handshake"), "unexpected detail: {detail}");
}

#[test]
fn a_spot_stream_that_keeps_delivering_keeps_its_retry_budget() {
    let stop = Arc::new(AtomicBool::new(false));
    let accepted = Arc::new(Mutex::new(0_u32));
    let listener = TcpListener::bind("127.0.0.1:0").expect("ws listener");
    let address = listener.local_addr().unwrap();
    listener.set_nonblocking(true).unwrap();
    let (server_stop, server_accepted) = (Arc::clone(&stop), Arc::clone(&accepted));
    thread::spawn(move || {
        while !server_stop.load(Ordering::Acquire) {
            let Ok((stream, _)) = listener.accept() else {
                thread::sleep(Duration::from_millis(5));
                continue;
            };
            stream.set_nonblocking(false).unwrap();
            let Ok(mut socket) = tungstenite::accept(stream) else {
                continue;
            };
            let _ = socket.read();
            let _ = socket.send(Message::Text(TRADE.into()));
            *server_accepted.lock().unwrap() += 1;
            let _ = socket.close(None);
            let _ = socket.flush();
        }
    });
    let mut adapter =
        BinanceSpotAdapter::start(spot_config(format!("ws://{address}/stream"))).unwrap();
    let until = Instant::now() + Duration::from_secs(3);
    while Instant::now() < until && *accepted.lock().unwrap() < 4 {
        let _ = adapter.poll();
        thread::sleep(Duration::from_millis(5));
    }
    let connections = *accepted.lock().unwrap();
    drop(adapter);
    stop.store(true, Ordering::Release);

    assert!(
        connections >= 4,
        "spot retired after {connections} healthy sessions with a retry limit of 1"
    );
}
