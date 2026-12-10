//! A reconnect inside one adapter reuses the instrument grid it already fetched,
//! and a new adapter seeded with the canonical owner's grid skips the fetch.
//!
//! The grid (tick and lot size) comes from exchangeInfo, the largest REST
//! response on the bootstrap path. Fetching it again on every recovery adds a
//! whole transport bound without new information. A snapshot that does not
//! fit the known grid drops it, so an exchange grid change is still picked up.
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

fn grid(tick: &str) -> v2_runtime_core::InstrumentGrid {
    let info = EXCHANGE_INFO.replace("0.10", tick);
    crate::parse_instrument_grid("BTCUSDT", &serde_json::from_str(&info).unwrap()).unwrap()
}

/// Starts an adapter seeded with `known` and counts exchangeInfo fetches until
/// its first admitted snapshot.
fn first_bootstrap_grid_fetches(known: v2_runtime_core::InstrumentGrid) -> (bool, u32) {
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
    config.stream_idle_limit = Some(Duration::from_secs(5));
    config.transport_timeout = Duration::from_millis(300);
    config.known_grid = Some(known);
    let mut adapter = BinancePublicAdapter::start(config).unwrap();
    let until = Instant::now() + Duration::from_secs(5);
    let mut admitted = false;
    while !admitted && Instant::now() < until {
        admitted = matches!(adapter.poll(), Ok(Some(MarketEvent::DepthSnapshot(_))));
        thread::sleep(Duration::from_millis(5));
    }
    adapter.stop();
    stop.store(true, Ordering::Release);
    (admitted, grids.load(Ordering::Acquire))
}

#[test]
fn a_new_adapter_seeded_with_the_known_grid_skips_exchange_info() {
    let (admitted, fetches) = first_bootstrap_grid_fetches(grid("0.10"));
    assert!(admitted, "the seeded adapter never bootstrapped");
    assert_eq!(fetches, 0, "a known grid was fetched again");
}

#[test]
fn a_snapshot_off_the_known_grid_drops_it_and_refetches_exchange_info() {
    // 100.0 and 101.0 are off a 1000.0 tick: the seeded grid is outdated.
    let (admitted, fetches) = first_bootstrap_grid_fetches(grid("1000.0"));
    assert!(admitted, "an outdated seeded grid was never replaced");
    assert_eq!(fetches, 1);
}
