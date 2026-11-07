use std::{
    thread,
    time::{Duration, Instant},
};

use crate::{
    FuturesMarketFamily,
    rpi_depth::{
        RpiDepthAdapter, RpiDepthConfig, RpiDepthIdentity, RpiDepthPayload, RpiTransportPolicy,
    },
};

const LIVE_WINDOW: Duration = Duration::from_secs(20);
const REQUIRED_DELTAS: u64 = 10;

#[test]
#[ignore = "requires credential-free Binance USD-M public network access"]
fn credential_free_live_rpi_depth_capability_is_explicit() {
    let adapter = RpiDepthAdapter::start(RpiDepthConfig {
        identity: RpiDepthIdentity {
            symbol: "BTCUSDT".to_owned(),
            pair: "BTCUSDT".to_owned(),
            market_family: FuturesMarketFamily::UsdM,
            source_revision: 700,
            source_fingerprint: 0x5e_b4_10,
        },
        websocket_endpoint: "wss://fstream.binance.com/public/ws".to_owned(),
        exchange_info_endpoint: "https://fapi.binance.com/fapi/v1/exchangeInfo".to_owned(),
        snapshot_endpoint: "https://fapi.binance.com/fapi/v1/rpiDepth".to_owned(),
        channel_capacity: 128,
        reconnect_limit: 3,
        reconnect_backoff: Duration::from_millis(100),
        generation_floor: 0,
        transport: RpiTransportPolicy::default(),
    })
    .expect("valid credential-free RPI configuration");

    let started = Instant::now();
    let mut snapshots = 0_u64;
    let mut deltas = 0_u64;
    let mut deepest_bid = 0_usize;
    let mut deepest_ask = 0_usize;
    let mut generation = 0_u64;
    let mut snapshot_update_id = 0_u64;
    let mut last_final_update_id = None;
    let mut last_ordinal = 0_u64;
    while started.elapsed() < LIVE_WINDOW && deltas < REQUIRED_DELTAS {
        match adapter.poll() {
            Some(RpiDepthPayload::Snapshot(value)) => {
                snapshots += 1;
                assert_eq!(snapshots, 1, "one generation publishes one bootstrap");
                assert_eq!(value.identity.symbol, "BTCUSDT");
                assert_eq!(value.identity.pair, "BTCUSDT");
                assert_eq!(value.identity.market_family, FuturesMarketFamily::UsdM);
                assert_eq!(value.identity.source_revision, 700);
                assert_eq!(value.identity.source_fingerprint, 0x5e_b4_10);
                assert!(value.grid.validate().is_ok());
                assert!(!value.bids.is_empty() && value.bids.len() <= 1_000);
                assert!(!value.asks.is_empty() && value.asks.len() <= 1_000);
                assert_eq!(value.apply_ordinal, 0);
                assert!(value.last_update_id > 0);
                assert!(value.transport_receive_time_us > 0);
                assert!(value.admission_time_us >= value.transport_receive_time_us);
                deepest_bid = deepest_bid.max(value.bids.len());
                deepest_ask = deepest_ask.max(value.asks.len());
                generation = value.source_generation;
                snapshot_update_id = value.last_update_id;
                last_final_update_id = None;
                last_ordinal = 0;
            }
            Some(RpiDepthPayload::Delta(value)) => {
                assert_eq!(snapshots, 1, "delta cannot precede bootstrap snapshot");
                assert_eq!(value.identity.symbol, "BTCUSDT");
                assert_eq!(value.identity.market_family, FuturesMarketFamily::UsdM);
                assert_eq!(value.source_generation, generation);
                assert_eq!(value.apply_ordinal, last_ordinal + 1);
                assert!(value.first_update_id <= value.final_update_id);
                assert!(value.bids.len() + value.asks.len() <= 2_000);
                assert!(value.transport_receive_time_us > 0);
                assert!(value.admission_time_us >= value.transport_receive_time_us);
                if let Some(previous) = last_final_update_id {
                    assert_eq!(value.previous_final_update_id, previous);
                } else {
                    assert!(value.final_update_id >= snapshot_update_id);
                }
                last_final_update_id = Some(value.final_update_id);
                last_ordinal = value.apply_ordinal;
                deltas += 1;
            }
            None => thread::sleep(Duration::from_millis(2)),
        }
    }

    let status = adapter.status();
    let stop_started = Instant::now();
    adapter.stop();
    let stop_ms = stop_started.elapsed().as_millis();
    if snapshots == 0 {
        let reason = status
            .last_error
            .as_deref()
            .expect("unavailable live capability must expose a provider/transport reason");
        assert_eq!(status.received, 0);
        assert!(stop_ms < 1_500, "unavailable RPI stop took {stop_ms} ms");
        println!(
            "ROADMAP_5E_RPI_LIVE=capability=unavailable;reason={reason:?};generation={};recoveries={};drops={};stop_ms={stop_ms}",
            status.generation, status.recoveries, status.drops,
        );
        return;
    }

    assert_eq!(snapshots, 1);
    assert!(
        deltas >= REQUIRED_DELTAS,
        "insufficient sustained RPI deltas"
    );
    assert_eq!(status.received, snapshots + deltas);
    assert_eq!(status.drops, 0);
    assert!(status.last_error.is_none(), "live source error: {status:?}");
    assert!(stop_ms < 1_500, "live RPI stop took {stop_ms} ms");
    println!(
        "ROADMAP_5E_RPI_LIVE=capability=supported;snapshots={snapshots};deltas={deltas};deepest_bid={deepest_bid};deepest_ask={deepest_ask};generation={generation};last_update_id={};received={};drops={};recoveries={};stop_ms={stop_ms}",
        last_final_update_id.unwrap_or(snapshot_update_id),
        status.received,
        status.drops,
        status.recoveries,
    );
}
