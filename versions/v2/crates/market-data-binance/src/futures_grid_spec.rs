//! A reconnect inside one adapter reuses the instrument grid it already fetched.
//!
//! The grid (tick and lot size) comes from exchangeInfo, the largest REST
//! response on the bootstrap path. Fetching it again on every reconnect adds a
//! whole transport bound to each recovery without new information; a new
//! adapter (deep refresh, replacement, Settings change) still fetches it fresh.
use std::{
    io::{Read, Write},
    net::TcpListener,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU32, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

use v2_runtime_core::MarketEvent;

use crate::{AdapterConfig, BinancePublicAdapter};

const EXCHANGE_INFO: &str = r#"{"symbols":[{"symbol":"BTCUSDT","filters":[{"filterType":"PRICE_FILTER","tickSize":"0.10"},{"filterType":"LOT_SIZE","stepSize":"0.001"}]}]}"#;
const SNAPSHOT: &str =
    r#"{"lastUpdateId":100,"bids":[["100.0","1.000"]],"asks":[["101.0","1.000"]]}"#;

/// Serves both REST bodies and counts exchangeInfo requests.
fn counting_http_server(stop: Arc<AtomicBool>, grids: Arc<AtomicU32>) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").expect("http listener");
    let address = listener.local_addr().unwrap();
    listener.set_nonblocking(true).unwrap();
    thread::spawn(move || {
        while !stop.load(Ordering::Acquire) {
            let Ok((mut stream, _)) = listener.accept() else {
                thread::sleep(Duration::from_millis(5));
                continue;
            };
            stream.set_nonblocking(false).unwrap();
            let _ = stream.set_read_timeout(Some(Duration::from_secs(1)));
            let mut request = [0_u8; 2048];
            let read = stream.read(&mut request).unwrap_or(0);
            let head = String::from_utf8_lossy(&request[..read]);
            let body = if head.contains("exchangeInfo") {
                grids.fetch_add(1, Ordering::AcqRel);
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

/// Accepts the stream and its subscription, then stays silent.
fn silent_websocket_server(stop: Arc<AtomicBool>) -> String {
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
            held.push(socket);
        }
    });
    format!("ws://{address}/public/stream")
}

#[test]
fn reconnects_of_one_adapter_reuse_its_instrument_grid() {
    let stop = Arc::new(AtomicBool::new(false));
    let grids = Arc::new(AtomicU32::new(0));
    let http = counting_http_server(Arc::clone(&stop), Arc::clone(&grids));
    let ws = silent_websocket_server(Arc::clone(&stop));
    let mut config = AdapterConfig::btcusdt();
    config.endpoint = ws;
    config.snapshot_endpoint = format!("{http}/fapi/v1/depth");
    config.exchange_info_endpoint = format!("{http}/fapi/v1/exchangeInfo");
    config.reconnect_limit = 4;
    config.reconnect_backoff = Duration::from_millis(10);
    config.stream_idle_limit = Some(Duration::from_millis(200));
    config.transport_timeout = Duration::from_millis(300);
    let mut adapter = BinancePublicAdapter::start(config).unwrap();

    let until = Instant::now() + Duration::from_secs(5);
    let mut snapshots = 0;
    while snapshots < 3 && Instant::now() < until {
        if let Ok(Some(MarketEvent::DepthSnapshot(_))) = adapter.poll() {
            snapshots += 1;
        }
        thread::sleep(Duration::from_millis(5));
    }
    adapter.stop();
    stop.store(true, Ordering::Release);

    assert!(snapshots >= 3, "three bootstraps expected, saw {snapshots}");
    assert_eq!(
        grids.load(Ordering::Acquire),
        1,
        "each reconnect fetched exchangeInfo again"
    );
}
