//! A source worker that exhausted its own reconnect budget must be replaced.
//!
//! Each adapter retires its network worker after consecutive failed attempts.
//! The market owner only creates an adapter where none is held, so a retired
//! worker must release its slot; otherwise its route stays silent for the life
//! of the process and only a terminal consumer watchdog can notice.
use super::*;
use crate::observation_pipeline::mark_transport_spec::fixture::Fixture;
use std::net::TcpListener;
use v2_market_data_binance::{
    AdapterConfig, ConnectionState, FuturesStreamRoute, SpotAdapterConfig,
};

fn closed_endpoint() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").expect("local port");
    let port = listener.local_addr().expect("local address").port();
    drop(listener);
    format!("127.0.0.1:{port}")
}

fn exited_futures_adapter(route: FuturesStreamRoute) -> BinancePublicAdapter {
    let mut config = match route {
        FuturesStreamRoute::Public => AdapterConfig::btcusdt(),
        FuturesStreamRoute::Market => AdapterConfig::btcusdt_market(),
    };
    let address = closed_endpoint();
    config.endpoint = format!("ws://{address}/stream");
    config.snapshot_endpoint = format!("http://{address}/depth");
    config.exchange_info_endpoint = format!("http://{address}/exchangeInfo");
    config.reconnect_limit = 0;
    config.reconnect_backoff = Duration::from_millis(1);
    config.transport_timeout = Duration::from_millis(200);
    let mut adapter = BinancePublicAdapter::start_with_generation_clock_and_provenance(
        config,
        SourceGenerationClock::default(),
        SourceProvenanceAuthority::new(0, 0),
    )
    .expect("adapter starts");
    let deadline = Instant::now() + Duration::from_secs(5);
    while adapter.status().state != ConnectionState::Unavailable {
        assert!(Instant::now() < deadline, "worker did not exit");
        let _ = adapter.poll();
        thread::sleep(Duration::from_millis(5));
    }
    adapter
}

fn exited_spot_adapter() -> BinanceSpotAdapter {
    let mut config = SpotAdapterConfig::btcusdt();
    config.endpoint = format!("ws://{}/stream", closed_endpoint());
    config.reconnect_limit = 0;
    config.reconnect_backoff = Duration::from_millis(1);
    let mut adapter = BinanceSpotAdapter::start(config).expect("spot adapter starts");
    let deadline = Instant::now() + Duration::from_secs(5);
    while adapter.status().state != ConnectionState::Unavailable {
        assert!(Instant::now() < deadline, "spot worker did not exit");
        let _ = adapter.poll();
        thread::sleep(Duration::from_millis(5));
    }
    adapter
}

#[test]
fn an_exited_depth_worker_releases_its_slot_for_a_newer_generation() {
    let f = Fixture::new();
    let mut worker = MarketWorker::new(f.pipeline.clone());
    worker.public_adapter = Some(exited_futures_adapter(FuturesStreamRoute::Public));
    worker.poll_sources(&f.state, &f.projection, &f.evidence);
    assert!(
        worker.public_adapter.is_none(),
        "an exited depth worker kept its slot, so ensure_adapters never replaces it"
    );
    assert!(
        worker.depth_generations.high_water() > 0,
        "the exited generation must floor its replacement"
    );
}

#[test]
fn an_exited_market_worker_releases_its_slot() {
    let f = Fixture::new();
    let mut worker = MarketWorker::new(f.pipeline.clone());
    worker.market_adapter = Some(exited_futures_adapter(FuturesStreamRoute::Market));
    worker.observed_market_drops = 3;
    worker.poll_sources(&f.state, &f.projection, &f.evidence);
    assert!(
        worker.market_adapter.is_none(),
        "exited market worker kept its slot"
    );
    assert_eq!(
        worker.observed_market_drops, 0,
        "replacement drop counter starts at zero"
    );
}

#[test]
fn an_exited_spot_worker_releases_its_slot() {
    let f = Fixture::new();
    let mut worker = MarketWorker::new(f.pipeline.clone());
    worker.spot_adapter = Some(exited_spot_adapter());
    worker.observed_spot_drops = 2;
    worker.poll_sources(&f.state, &f.projection, &f.evidence);
    assert!(
        worker.spot_adapter.is_none(),
        "exited spot worker kept its slot"
    );
    assert_eq!(
        worker.observed_spot_drops, 0,
        "replacement drop counter starts at zero"
    );
}

#[test]
fn a_live_depth_worker_keeps_its_slot() {
    let f = Fixture::new();
    let mut worker = MarketWorker::new(f.pipeline.clone());
    let mut config = AdapterConfig::btcusdt();
    let address = closed_endpoint();
    config.endpoint = format!("ws://{address}/stream");
    config.snapshot_endpoint = format!("http://{address}/depth");
    config.exchange_info_endpoint = format!("http://{address}/exchangeInfo");
    config.reconnect_backoff = Duration::from_secs(30);
    config.transport_timeout = Duration::from_millis(200);
    worker.public_adapter = Some(
        BinancePublicAdapter::start_with_generation_clock_and_provenance(
            config,
            SourceGenerationClock::default(),
            SourceProvenanceAuthority::new(0, 0),
        )
        .expect("adapter starts"),
    );
    worker.poll_sources(&f.state, &f.projection, &f.evidence);
    assert!(
        worker.public_adapter.is_some(),
        "a worker still inside its own backoff is recovering, not exited"
    );
}
