use std::sync::Arc;

use v2_market_data_binance::{
    FuturesMarketFamily, rpi_depth::RpiDepthIdentity as AdapterIdentity,
    rpi_depth::RpiDepthMetadataEndpoint as AdapterMetadataEndpoint,
    rpi_depth::RpiDepthMetadataFilter as AdapterMetadataFilter,
    rpi_depth::RpiDepthPayload as AdapterPayload, rpi_depth::RpiDepthSnapshot as AdapterSnapshot,
};
use v2_market_observation::{MarketFamily, RpiDepthLossCause, RpiDepthObservation, SourceRoute};
use v2_runtime_core::{InstrumentGrid, SettingsCandidate, SettingsPort};

use crate::observation_pipeline::{
    rpi_depth_ingress::{RpiDepthIngress, RpiDepthIngressOutcome},
    rpi_depth_mapper::map_rpi_depth,
    rpi_depth_source::{RpiDepthSourceSink, project_rpi_depth_config},
};

fn settings(enabled: bool) -> v2_runtime_core::SharedSettingsSnapshot {
    let port = SettingsPort::new();
    let mut candidate = SettingsCandidate::minimal("BTCUSDT");
    candidate.observation_policy.rpi_depth_source = enabled;
    port.apply(candidate).expect("settings")
}

fn adapter_snapshot(revision: u64, fingerprint: u64, generation: u64) -> AdapterPayload {
    let grid = InstrumentGrid::from_increments("0.10", "0.001").expect("grid");
    AdapterPayload::Snapshot(AdapterSnapshot {
        identity: AdapterIdentity {
            symbol: "BTCUSDT".to_owned(),
            pair: "BTCUSDT".to_owned(),
            market_family: FuturesMarketFamily::UsdM,
            source_revision: revision,
            source_fingerprint: fingerprint,
        },
        last_update_id: 100,
        event_time_us: 1_000,
        transaction_time_us: 900,
        transport_receive_time_us: 1_100,
        admission_time_us: 1_200,
        source_generation: generation,
        apply_ordinal: 0,
        grid,
        metadata_fetch_time_us: 900,
        metadata_endpoint: AdapterMetadataEndpoint::UsdMExchangeInfo,
        price_filter: AdapterMetadataFilter::PriceFilterTickSize,
        quantity_filter: AdapterMetadataFilter::LotSizeStepSize,
        bids: vec![grid.parse_exact_level("100.00", "1.000").expect("bid")],
        asks: vec![grid.parse_exact_level("100.10", "2.000").expect("ask")],
        provider_hides_crossed_levels: true,
    })
}

#[test]
fn source_projection_is_disabled_or_retains_exact_settings_provenance() {
    assert!(project_rpi_depth_config(&settings(false)).is_none());
    let settings = settings(true);
    let config = project_rpi_depth_config(&settings).expect("RPI config");

    assert_eq!(config.identity.symbol, "BTCUSDT");
    assert_eq!(config.identity.pair, "BTCUSDT");
    assert_eq!(config.identity.source_revision, settings.revision());
    assert_eq!(config.identity.source_fingerprint, settings.fingerprint());
    assert_eq!(
        config.websocket_endpoint,
        "wss://fstream.binance.com/public/ws"
    );
    assert_eq!(
        config.channel_capacity,
        settings.candidate().observation_policy.depth_queue_capacity
    );
}

#[test]
fn mapper_moves_exact_rpi_payload_without_touching_generic_observation_payload() {
    let settings = settings(true);
    let work = map_rpi_depth(
        adapter_snapshot(settings.revision(), settings.fingerprint(), 7),
        settings.clone(),
    )
    .expect("mapped RPI depth");
    let RpiDepthObservation::Snapshot(snapshot) = &work.observation else {
        panic!("snapshot");
    };

    assert!(Arc::ptr_eq(&work.settings, &settings));
    assert_eq!(snapshot.identity.market_family, MarketFamily::UsdM);
    assert_eq!(snapshot.identity.route, SourceRoute::RpiDepth);
    assert_eq!(snapshot.identity.source_generation, 7);
    assert_eq!(snapshot.last_update_id, 100);
    assert_eq!(snapshot.bids[0].quantity.0, 1_000);
    assert_eq!(
        snapshot
            .grid_provenance
            .expect("grid provenance")
            .source_generation,
        7
    );
    assert!(snapshot.provider_hides_crossed_levels);
}

#[test]
fn mapper_rejects_torn_settings_identity() {
    let first = settings(true);
    let port = SettingsPort::new();
    let mut candidate = SettingsCandidate::minimal("BTCUSDT");
    candidate.observation_policy.rpi_depth_source = true;
    candidate.leverage = 2.0;
    let second = port.apply(candidate).expect("different settings identity");
    assert_ne!(first.fingerprint(), second.fingerprint());
    assert!(
        map_rpi_depth(
            adapter_snapshot(first.revision(), first.fingerprint(), 1),
            second,
        )
        .is_err()
    );
}

#[test]
fn rpi_ingress_enforces_item_and_weighted_byte_limits_without_waiting() {
    let settings = settings(true);
    let first = map_rpi_depth(
        adapter_snapshot(settings.revision(), settings.fingerprint(), 1),
        settings.clone(),
    )
    .expect("first");
    let charge = first.charged_bytes;
    let second = first.clone();
    let (ingress, mut receiver) = RpiDepthIngress::with_limits(1, charge);

    assert_eq!(ingress.try_publish(first), RpiDepthIngressOutcome::Accepted);
    assert_eq!(ingress.try_publish(second), RpiDepthIngressOutcome::Full);
    let saturated = ingress.snapshot();
    assert_eq!(saturated.depth, 1);
    assert_eq!(saturated.bytes, charge);
    assert_eq!(saturated.drops, 1);

    assert!(receiver.try_next().is_some());
    let drained = ingress.snapshot();
    assert_eq!(drained.depth, 0);
    assert_eq!(drained.bytes, 0);
}

#[test]
fn rpi_ingress_byte_limit_is_independent_from_its_item_limit() {
    let settings = settings(true);
    let first = map_rpi_depth(
        adapter_snapshot(settings.revision(), settings.fingerprint(), 1),
        settings.clone(),
    )
    .expect("first");
    let charge = first.charged_bytes;
    let second = first.clone();
    let (ingress, mut receiver) = RpiDepthIngress::with_limits(2, charge);

    assert_eq!(ingress.try_publish(first), RpiDepthIngressOutcome::Accepted);
    assert_eq!(ingress.try_publish(second), RpiDepthIngressOutcome::Full);
    assert_eq!(ingress.snapshot().depth, 1);
    assert!(receiver.try_next().is_some());
    assert_eq!(ingress.snapshot().bytes, 0);
}

#[test]
fn source_sink_uses_the_complete_settings_allocation_and_default_byte_bound() {
    let settings = settings(true);
    let payload = adapter_snapshot(settings.revision(), settings.fingerprint(), 1);
    let (sink, mut receiver) = RpiDepthSourceSink::bounded(settings.clone());

    assert_eq!(
        sink.try_publish(payload).expect("mapped source payload"),
        RpiDepthIngressOutcome::Accepted
    );
    let queued = sink.ingress().snapshot();
    assert_eq!(
        queued.item_capacity,
        settings.candidate().observation_policy.depth_queue_capacity
    );
    assert_eq!(queued.byte_capacity, 8 * 1024 * 1024);
    let item = receiver.try_next().expect("source item");
    assert!(Arc::ptr_eq(&item.settings, &settings));
    assert!(item.admitted_at.elapsed().as_secs() < 1);
}

#[test]
fn item_and_byte_rejection_retain_exact_rpi_loss_lineage() {
    let settings = settings(true);
    let item = map_rpi_depth(
        adapter_snapshot(settings.revision(), settings.fingerprint(), 9),
        settings,
    )
    .expect("item");
    let charge = item.charged_bytes;

    let (item_limited, _receiver) = RpiDepthIngress::with_limits(1, charge * 2);
    assert_eq!(
        item_limited.try_publish(item.clone()),
        RpiDepthIngressOutcome::Accepted
    );
    assert_eq!(
        item_limited.try_publish(item.clone()),
        RpiDepthIngressOutcome::Full
    );
    let item_loss = item_limited.take_losses().pop().expect("item loss");
    assert_eq!(
        item_loss.lineage.cause,
        RpiDepthLossCause::AdmissionItemLimit
    );
    assert_eq!(item_loss.lineage.source_generation, 9);
    assert_eq!(item_loss.lineage.snapshot_update_id, Some(100));
    assert_eq!(item_loss.grid_provenance.source_generation, 9);

    let (byte_limited, _receiver) = RpiDepthIngress::with_limits(2, charge);
    assert_eq!(
        byte_limited.try_publish(item.clone()),
        RpiDepthIngressOutcome::Accepted
    );
    assert_eq!(byte_limited.try_publish(item), RpiDepthIngressOutcome::Full);
    let byte_loss = byte_limited.take_losses().pop().expect("byte loss");
    assert_eq!(
        byte_loss.lineage.cause,
        RpiDepthLossCause::AdmissionByteLimit
    );
    assert_eq!(byte_loss.lineage.source_generation, 9);
    assert_eq!(byte_loss.lineage.snapshot_update_id, Some(100));
    assert_eq!(byte_loss.grid_provenance.source_generation, 9);
}
