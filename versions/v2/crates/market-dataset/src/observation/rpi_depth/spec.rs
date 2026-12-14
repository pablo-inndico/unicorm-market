use std::{
    fs,
    sync::atomic::{AtomicU64, Ordering},
};

use v2_market_observation::{
    IdentityProvenance, MarketFamily, PairIdentity, RpiDepthDelta, RpiDepthGridEndpoint,
    RpiDepthGridFilter, RpiDepthGridProvenance, RpiDepthObservation, RpiDepthSnapshot,
    SourceIdentity, SourceRoute, VenueId,
};
use v2_runtime_core::{
    ExactBookLevel, InstrumentGrid, PriceTicks, QuantityLots, SettingsCandidate, SettingsPort,
};

use super::{
    RpiDepthGenerationMetadata, RpiDepthGenerationReason, RpiDepthGenerationRecord, RpiDepthRecord,
    RpiDepthRecorder, RpiDepthRecorderAdmission, RpiDepthRecorderConfig, RpiDepthRecorderLossCause,
    read_rpi_depth_capture,
};
use crate::observation::BaseCaptureRunId;

#[path = "row_budget_spec.rs"]
mod row_budget_spec;

static NEXT_ROOT: AtomicU64 = AtomicU64::new(1);

fn settings() -> v2_runtime_core::SharedSettingsSnapshot {
    let port = SettingsPort::new();
    let mut candidate = SettingsCandidate::minimal("BTCUSDT");
    candidate.observation_policy.rpi_depth_source = true;
    candidate.observation_policy.companion_recording_enabled = true;
    port.apply(candidate).unwrap()
}

fn identity(settings: &v2_runtime_core::SharedSettingsSnapshot, generation: u64) -> SourceIdentity {
    SourceIdentity::new(
        VenueId::Binance,
        MarketFamily::UsdM,
        PairIdentity::new("BTCUSDT").unwrap(),
        SourceRoute::RpiDepth,
        IdentityProvenance::PayloadVerified,
        generation,
        settings.revision(),
        settings.fingerprint(),
    )
}

fn transition(
    settings: &v2_runtime_core::SharedSettingsSnapshot,
    generation: u64,
) -> RpiDepthRecord {
    let grid = InstrumentGrid::from_increments("0.10", "0.001").unwrap();
    RpiDepthRecord::Generation(RpiDepthGenerationRecord {
        identity: identity(settings, generation),
        previous_generation: generation.checked_sub(1).filter(|value| *value > 0),
        transition_time_us: generation * 1_000,
        reason: if generation == 1 {
            RpiDepthGenerationReason::Started
        } else {
            RpiDepthGenerationReason::Recovery
        },
        metadata: RpiDepthGenerationMetadata::Exact {
            grid,
            provenance: grid_provenance(generation),
        },
    })
}

fn grid_provenance(generation: u64) -> RpiDepthGridProvenance {
    RpiDepthGridProvenance {
        endpoint: RpiDepthGridEndpoint::BinanceUsdMExchangeInfo,
        market_family: MarketFamily::UsdM,
        symbol: PairIdentity::new("BTCUSDT").unwrap(),
        price_filter: RpiDepthGridFilter::PriceFilterTickSize,
        quantity_filter: RpiDepthGridFilter::LotSizeStepSize,
        metadata_fetch_time_us: generation * 100,
        source_generation: generation,
    }
}

fn snapshot(settings: &v2_runtime_core::SharedSettingsSnapshot) -> RpiDepthRecord {
    RpiDepthRecord::Observation(RpiDepthObservation::Snapshot(RpiDepthSnapshot {
        identity: identity(settings, 1),
        last_update_id: 100,
        event_time_us: 1_000,
        transaction_time_us: 990,
        transport_receive_time_us: 1_010,
        admission_time_us: 1_020,
        apply_ordinal: 0,
        grid: InstrumentGrid::from_increments("0.10", "0.001").unwrap(),
        grid_provenance: Some(grid_provenance(1)),
        bids: vec![ExactBookLevel {
            price: PriceTicks(1_000),
            quantity: QuantityLots(10),
        }],
        asks: vec![ExactBookLevel {
            price: PriceTicks(1_001),
            quantity: QuantityLots(10),
        }],
        provider_hides_crossed_levels: true,
    }))
}

#[test]
fn blocked_writer_enforces_both_bounds_and_preserves_exact_loss_lineage() {
    let root = std::env::temp_dir().join(format!(
        "v2-rpi-blocked-writer-{}-{}",
        std::process::id(),
        NEXT_ROOT.fetch_add(1, Ordering::Relaxed)
    ));
    let settings = settings();
    let base = BaseCaptureRunId::new("base-rpi-blocked").unwrap();
    let config = RpiDepthRecorderConfig {
        item_capacity: 2,
        byte_capacity: 4_096,
        segment_max_bytes: 2_048,
        retention_segments: 4,
        loss_lineage_capacity: 4,
    };
    let (recorder, gate) = RpiDepthRecorder::start_with_blocked_worker(
        root.clone(),
        settings.clone(),
        base.clone(),
        config,
    )
    .unwrap();
    let first = recorder.try_record(transition(&settings, 1), settings.clone());
    let second = recorder.try_record(snapshot(&settings), settings.clone());
    let rejected = recorder.try_record(transition(&settings, 2), settings.clone());
    let status = recorder.status();
    let pressure = recorder.pressure();
    gate.release();

    assert_eq!(first, RpiDepthRecorderAdmission::Accepted);
    assert_eq!(second, RpiDepthRecorderAdmission::Accepted);
    assert_eq!(rejected, RpiDepthRecorderAdmission::Full);
    assert_eq!(status.depth, config.item_capacity);
    assert!(status.retained_bytes <= config.byte_capacity);
    assert_eq!(status.high_water, config.item_capacity);
    assert_eq!(status.drops, 1);
    assert!(pressure.available);
    assert_eq!(pressure.depth, status.depth);
    assert_eq!(pressure.high_water, status.high_water);
    assert_eq!(pressure.retained_bytes, status.retained_bytes);
    assert_eq!(pressure.drops, status.drops);

    recorder.close().unwrap();
    let capture =
        read_rpi_depth_capture(&root, &base, settings.revision(), settings.fingerprint()).unwrap();
    assert_eq!(capture.losses.len(), 1);
    assert_eq!(
        capture.losses[0].cause,
        RpiDepthRecorderLossCause::ItemLimit
    );
    assert_eq!(capture.losses[0].source_generation, 2);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn legacy_generation_row_remains_readable_without_fabricated_provenance() {
    let settings = settings();
    let mut row = vec![4];
    super::cursor::encode_identity(&mut row, identity(&settings, 1)).unwrap();
    super::cursor::push_option_u64(&mut row, None);
    super::cursor::push_u64(&mut row, 1_000);
    row.push(1);

    let decoded = super::record::decode_rpi_depth_row(&row).unwrap();
    let RpiDepthRecord::Generation(header) = decoded else {
        panic!("legacy generation row");
    };
    assert_eq!(
        header.metadata,
        RpiDepthGenerationMetadata::LegacyUnavailable
    );
}

#[test]
fn legacy_snapshot_and_delta_rows_remain_readable_without_fabricated_provenance() {
    let settings = settings();
    let grid = InstrumentGrid::from_increments("0.10", "0.001").unwrap();
    let snapshot = RpiDepthSnapshot {
        identity: identity(&settings, 1),
        last_update_id: 100,
        event_time_us: 1_000,
        transaction_time_us: 990,
        transport_receive_time_us: 1_010,
        admission_time_us: 1_020,
        apply_ordinal: 0,
        grid,
        grid_provenance: None,
        bids: vec![ExactBookLevel {
            price: PriceTicks(1_000),
            quantity: QuantityLots(10),
        }],
        asks: Vec::new(),
        provider_hides_crossed_levels: true,
    };
    let delta = RpiDepthDelta {
        identity: identity(&settings, 1),
        event_time_us: 1_100,
        transaction_time_us: 1_090,
        first_update_id: 101,
        final_update_id: 101,
        previous_final_update_id: 100,
        transport_receive_time_us: 1_110,
        admission_time_us: 1_120,
        apply_ordinal: 1,
        grid,
        grid_provenance: None,
        bids: Vec::new(),
        asks: Vec::new(),
    };

    let decoded_snapshot = super::record::decode_rpi_depth_row(&legacy_snapshot_row(&snapshot))
        .expect("legacy snapshot");
    let decoded_delta =
        super::record::decode_rpi_depth_row(&legacy_delta_row(&delta)).expect("legacy delta");

    assert_eq!(
        decoded_snapshot,
        RpiDepthRecord::Observation(RpiDepthObservation::Snapshot(snapshot))
    );
    assert_eq!(
        decoded_delta,
        RpiDepthRecord::Observation(RpiDepthObservation::Delta(delta))
    );
}

fn legacy_snapshot_row(value: &RpiDepthSnapshot) -> Vec<u8> {
    let mut row = vec![1];
    super::cursor::encode_identity(&mut row, value.identity).unwrap();
    for number in [
        value.last_update_id,
        value.event_time_us,
        value.transaction_time_us,
        value.transport_receive_time_us,
        value.admission_time_us,
        value.apply_ordinal,
    ] {
        super::cursor::push_u64(&mut row, number);
    }
    super::cursor::encode_grid(&mut row, value.grid);
    row.push(u8::from(value.provider_hides_crossed_levels));
    super::cursor::encode_levels(&mut row, &value.bids).unwrap();
    super::cursor::encode_levels(&mut row, &value.asks).unwrap();
    row
}

fn legacy_delta_row(value: &RpiDepthDelta) -> Vec<u8> {
    let mut row = vec![2];
    super::cursor::encode_identity(&mut row, value.identity).unwrap();
    for number in [
        value.event_time_us,
        value.transaction_time_us,
        value.first_update_id,
        value.final_update_id,
        value.previous_final_update_id,
        value.transport_receive_time_us,
        value.admission_time_us,
        value.apply_ordinal,
    ] {
        super::cursor::push_u64(&mut row, number);
    }
    super::cursor::encode_grid(&mut row, value.grid);
    super::cursor::encode_levels(&mut row, &value.bids).unwrap();
    super::cursor::encode_levels(&mut row, &value.asks).unwrap();
    row
}
