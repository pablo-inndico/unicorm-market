//! Regressions for the canonical depth route's bounded liveness.
//!
//! The 2026-12-08 calendar-v3 run lost its canonical book at 00:23:44 and
//! stopped 30 s later with no depth loss boundary: an established stream that
//! goes silent, or a REST request that never answers, used to wait forever.
use std::{
    io::{Read, Write},
    net::TcpListener,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

use v2_runtime_core::MarketEvent;

use crate::{AdapterConfig, AdapterTelemetry, BinancePublicAdapter, futures_worker};

const EXCHANGE_INFO: &str = r#"{"symbols":[{"symbol":"BTCUSDT","filters":[{"filterType":"PRICE_FILTER","tickSize":"0.10"},{"filterType":"LOT_SIZE","stepSize":"0.001"}]}]}"#;
const SNAPSHOT: &str =
    r#"{"lastUpdateId":100,"bids":[["100.0","1.000"]],"asks":[["101.0","1.000"]]}"#;

/// Serves exchangeInfo and the depth snapshot; `silent` accepts without answering.
fn http_server(silent: bool, stop: Arc<AtomicBool>) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").expect("http listener");
    let address = listener.local_addr().unwrap();
    listener.set_nonblocking(true).unwrap();
    thread::spawn(move || {
        let mut held = Vec::new();
        while !stop.load(Ordering::Acquire) {
            let Ok((mut stream, _)) = listener.accept() else {
                thread::sleep(Duration::from_millis(5));
                continue;
            };
            stream.set_nonblocking(false).unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(1)))
                .unwrap();
            let mut request = [0_u8; 2048];
            let read = stream.read(&mut request).unwrap_or(0);
            if silent {
                held.push(stream);
                continue;
            }
            let head = String::from_utf8_lossy(&request[..read]);
            let body = if head.contains("exchangeInfo") {
                EXCHANGE_INFO
            } else {
                SNAPSHOT
            };
            let _ = write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
        }
    });
    format!("http://{address}")
}

/// Completes the WebSocket handshake, reads the subscription, then stays silent.
fn silent_websocket_server(stop: Arc<AtomicBool>, accepted: Arc<Mutex<u32>>) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").expect("ws listener");
    let address = listener.local_addr().unwrap();
    listener.set_nonblocking(true).unwrap();
    thread::spawn(move || {
        let mut held = Vec::new();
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
            *accepted.lock().unwrap() += 1;
            held.push(socket);
        }
    });
    format!("ws://{address}/public/stream")
}

fn local_config(http: &str, ws: &str) -> AdapterConfig {
    let mut config = AdapterConfig::btcusdt();
    config.endpoint = ws.to_owned();
    config.snapshot_endpoint = format!("{http}/fapi/v1/depth");
    config.exchange_info_endpoint = format!("{http}/fapi/v1/exchangeInfo");
    config.reconnect_limit = 2;
    config.reconnect_backoff = Duration::from_millis(10);
    config.stream_idle_limit = Some(Duration::from_millis(300));
    config.transport_timeout = Duration::from_millis(300);
    config
}

fn wait_for_recovery(adapter: &mut BinancePublicAdapter, deadline: Duration) -> (bool, u64) {
    let until = Instant::now() + deadline;
    let mut snapshots = 0;
    while Instant::now() < until {
        if let Ok(Some(MarketEvent::DepthSnapshot(_))) = adapter.poll() {
            snapshots += 1;
        }
        if adapter.status().recovery_attempts > 0 {
            return (true, snapshots);
        }
        thread::sleep(Duration::from_millis(5));
    }
    (false, snapshots)
}

#[test]
fn silent_established_depth_stream_fails_as_transport_loss_within_its_idle_bound() {
    let stop = Arc::new(AtomicBool::new(false));
    let accepted = Arc::new(Mutex::new(0));
    let http = http_server(false, Arc::clone(&stop));
    let ws = silent_websocket_server(Arc::clone(&stop), Arc::clone(&accepted));
    let mut adapter = BinancePublicAdapter::start(local_config(&http, &ws)).unwrap();

    let (recovered, snapshots) = wait_for_recovery(&mut adapter, Duration::from_secs(3));
    let status = adapter.status();
    adapter.stop();
    stop.store(true, Ordering::Release);

    assert!(
        snapshots >= 1,
        "the bootstrap snapshot must be admitted first"
    );
    assert!(
        recovered,
        "a silent depth stream was never recovered: {status:?}"
    );
    assert_eq!(status.recovery_cause.as_deref(), Some("transport"));
    assert!(
        status.loss_boundaries >= 1,
        "silence must be an explicit loss"
    );
}

#[test]
fn unanswered_rest_bootstrap_fails_within_the_transport_bound() {
    let stop = Arc::new(AtomicBool::new(false));
    let accepted = Arc::new(Mutex::new(0));
    let http = http_server(true, Arc::clone(&stop));
    let ws = silent_websocket_server(Arc::clone(&stop), Arc::clone(&accepted));
    let mut adapter = BinancePublicAdapter::start(local_config(&http, &ws)).unwrap();

    let (recovered, _) = wait_for_recovery(&mut adapter, Duration::from_secs(3));
    let status = adapter.status();
    adapter.stop();
    stop.store(true, Ordering::Release);

    assert!(
        recovered,
        "an unanswered REST request blocked recovery: {status:?}"
    );
    assert_eq!(status.recovery_cause.as_deref(), Some("snapshot"));
}

#[test]
fn unanswered_websocket_handshake_fails_within_the_transport_bound() {
    let stop = Arc::new(AtomicBool::new(false));
    let http = http_server(false, Arc::clone(&stop));
    let listener = TcpListener::bind("127.0.0.1:0").expect("mute listener");
    let ws = format!("ws://{}/public/stream", listener.local_addr().unwrap());
    let mut adapter = BinancePublicAdapter::start(local_config(&http, &ws)).unwrap();

    let (recovered, _) = wait_for_recovery(&mut adapter, Duration::from_secs(3));
    let status = adapter.status();
    adapter.stop();
    stop.store(true, Ordering::Release);
    drop(listener);

    assert!(
        recovered,
        "an unanswered handshake blocked recovery: {status:?}"
    );
    assert_eq!(status.recovery_cause.as_deref(), Some("transport"));
}

#[test]
fn a_recovered_stream_restores_the_full_reconnect_budget() {
    let mut config = AdapterConfig::btcusdt();
    config.reconnect_limit = 1;
    config.reconnect_backoff = Duration::ZERO;
    let telemetry = AdapterTelemetry::default();
    let stop = AtomicBool::new(false);
    let mut generations = Vec::new();

    futures_worker::run_recovery_attempts(&config, &stop, &telemetry, |generation| {
        generations.push(generation);
        if generations.len() == 6 {
            return Ok(());
        }
        // Each attempt bootstraps successfully before its stream later fails.
        telemetry.recovery_started_us.store(0, Ordering::Relaxed);
        Err(futures_worker::Failure::transport("later loss".to_owned()))
    });

    assert_eq!(generations, vec![1, 2, 3, 4, 5, 6]);
}

#[test]
fn consecutive_failed_bootstraps_still_exhaust_the_reconnect_budget() {
    let mut config = AdapterConfig::btcusdt();
    config.reconnect_limit = 1;
    config.reconnect_backoff = Duration::ZERO;
    let telemetry = AdapterTelemetry::default();
    let stop = AtomicBool::new(false);
    let mut generations = Vec::new();

    futures_worker::run_recovery_attempts(&config, &stop, &telemetry, |generation| {
        generations.push(generation);
        Err(futures_worker::Failure::snapshot("unavailable".to_owned()))
    });

    assert_eq!(generations, vec![1, 2]);
}

/// 2026-12-08 resilience capture: twice a stalled TLS handshake reached the
/// read bound and native-tls reported it as WouldBlock, which tungstenite
/// treats as a bug and panics on ("TLS handshake not blocked"). The depth
/// thread died instead of returning a transport loss.
#[test]
fn a_stalled_tls_handshake_fails_as_a_transport_loss_without_panicking() {
    let listener = TcpListener::bind("127.0.0.1:0").expect("mute tls listener");
    let endpoint = format!("wss://{}/public/stream", listener.local_addr().unwrap());
    let started = Instant::now();
    let outcome = thread::spawn(move || {
        super::transport::connect_bounded(&endpoint, Duration::from_millis(300))
            .err()
            .map(|failure| failure.code())
    })
    .join();
    drop(listener);

    let failure = outcome.expect("a stalled TLS handshake panicked the connecting thread");
    assert!(failure.is_some(), "a mute TLS peer must not yield a socket");
    assert!(
        started.elapsed() < Duration::from_secs(3),
        "the TLS handshake exceeded its bound"
    );
}

#[path = "stream_silence_spec.rs"]
mod stream_silence;
