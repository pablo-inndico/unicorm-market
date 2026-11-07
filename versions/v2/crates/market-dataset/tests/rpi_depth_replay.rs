#![cfg(feature = "roadmap-5e")]

use v2_market_dataset::{
    RpiDepthGenerationMetadata, RpiDepthGenerationReason, RpiDepthGenerationRecord, RpiDepthRecord,
    decode_rpi_depth_segment, encode_rpi_depth_segment, replay_rpi_depth_records,
};
use v2_market_observation::{
    IdentityProvenance, MarketFamily, PairIdentity, RpiDepthDelta, RpiDepthGridEndpoint,
    RpiDepthGridFilter, RpiDepthGridProvenance, RpiDepthLossCause, RpiDepthLossLineage,
    RpiDepthObservation, RpiDepthSnapshot, SourceIdentity, SourceRoute, VenueId,
};
use v2_runtime_core::{ExactBookLevel, InstrumentGrid, PriceTicks, QuantityLots};

fn identity(generation: u64) -> SourceIdentity {
    SourceIdentity::new(
        VenueId::Binance,
        MarketFamily::UsdM,
        PairIdentity::new("BTCUSDT").unwrap(),
        SourceRoute::RpiDepth,
        IdentityProvenance::PayloadVerified,
        generation,
        9,
        0x1234,
    )
}

fn grid() -> InstrumentGrid {
    InstrumentGrid::from_increments("0.10", "0.001").unwrap()
}

fn provenance(generation: u64) -> RpiDepthGridProvenance {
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

fn level(price: i64, quantity: i64) -> ExactBookLevel {
    ExactBookLevel {
        price: PriceTicks(price),
        quantity: QuantityLots(quantity),
    }
}

fn generation(current: u64, previous: Option<u64>) -> RpiDepthRecord {
    RpiDepthRecord::Generation(RpiDepthGenerationRecord {
        identity: identity(current),
        previous_generation: previous,
        transition_time_us: current * 1_000,
        reason: if previous.is_some() {
            RpiDepthGenerationReason::Recovery
        } else {
            RpiDepthGenerationReason::Started
        },
        metadata: RpiDepthGenerationMetadata::Exact {
            grid: grid(),
            provenance: provenance(current),
        },
    })
}

fn snapshot(generation: u64, update: u64) -> RpiDepthRecord {
    RpiDepthRecord::Observation(RpiDepthObservation::Snapshot(RpiDepthSnapshot {
        identity: identity(generation),
        last_update_id: update,
        event_time_us: generation * 1_000,
        transaction_time_us: generation * 1_000 - 10,
        transport_receive_time_us: generation * 1_000 + 10,
        admission_time_us: generation * 1_000 + 20,
        apply_ordinal: 0,
        grid: grid(),
        grid_provenance: Some(provenance(generation)),
        bids: vec![level(1_000, 10)],
        asks: vec![level(1_001, 10)],
        provider_hides_crossed_levels: true,
    }))
}

fn delta(
    generation: u64,
    ordinal: u64,
    first: u64,
    final_id: u64,
    previous: u64,
) -> RpiDepthRecord {
    RpiDepthRecord::Observation(RpiDepthObservation::Delta(RpiDepthDelta {
        identity: identity(generation),
        event_time_us: generation * 1_000 + ordinal,
        transaction_time_us: generation * 1_000 + ordinal - 1,
        first_update_id: first,
        final_update_id: final_id,
        previous_final_update_id: previous,
        transport_receive_time_us: generation * 1_000 + ordinal + 10,
        admission_time_us: generation * 1_000 + ordinal + 20,
        apply_ordinal: ordinal,
        grid: grid(),
        grid_provenance: Some(provenance(generation)),
        bids: vec![level(1_000 + ordinal as i64, 20)],
        asks: Vec::new(),
    }))
}

fn admission_loss(generation: u64, ordinal: u64) -> RpiDepthRecord {
    RpiDepthRecord::Loss(RpiDepthLossLineage {
        cause: RpiDepthLossCause::AdmissionItemLimit,
        expected_previous_u: None,
        observed_pu: None,
        observed_first_u: None,
        observed_final_u: None,
        snapshot_update_id: Some(100),
        source_generation: generation,
        apply_ordinal: ordinal,
        transport_receive_time_us: generation * 1_000 + ordinal + 10,
        admission_time_us: generation * 1_000 + ordinal + 20,
    })
}

fn delta_admission_loss(generation: u64, ordinal: u64) -> RpiDepthRecord {
    RpiDepthRecord::Loss(RpiDepthLossLineage {
        cause: RpiDepthLossCause::AdmissionByteLimit,
        expected_previous_u: None,
        observed_pu: Some(100),
        observed_first_u: Some(101),
        observed_final_u: Some(102),
        snapshot_update_id: None,
        source_generation: generation,
        apply_ordinal: ordinal,
        transport_receive_time_us: generation * 1_000 + ordinal + 10,
        admission_time_us: generation * 1_000 + ordinal + 20,
    })
}

#[test]
fn replay_requires_snapshot_before_delta_and_reconstructs_each_generation_independently() {
    let records = vec![
        generation(1, None),
        snapshot(1, 100),
        delta(1, 1, 99, 101, 98),
        delta(1, 2, 102, 102, 101),
        generation(2, Some(1)),
        snapshot(2, 200),
        delta(2, 1, 199, 201, 198),
    ];
    let replay = replay_rpi_depth_records(&records, 1_000).unwrap();
    let book = replay.book.unwrap();
    assert_eq!(book.identity.source_generation, 2);
    assert_eq!(book.last_update_id, 201);
    assert_eq!(book.apply_ordinal, 1);
    assert_eq!(replay.generation_transitions, 2);
    assert_eq!(replay.applied_observations, 5);
}

#[test]
fn replay_fails_at_first_missing_snapshot_ordinal_or_sequence_tuple() {
    let delta_first = vec![generation(1, None), delta(1, 1, 99, 101, 98)];
    let error = replay_rpi_depth_records(&delta_first, 1_000).unwrap_err();
    assert!(error.contains("rpi record 1"), "{error}");
    assert!(error.contains("snapshot"), "{error}");

    let ordinal_gap = vec![
        generation(1, None),
        snapshot(1, 100),
        delta(1, 2, 99, 101, 98),
    ];
    let error = replay_rpi_depth_records(&ordinal_gap, 1_000).unwrap_err();
    assert!(error.contains("rpi record 2"), "{error}");
    assert!(error.contains("ordinal"), "{error}");

    let sequence_gap = vec![
        generation(1, None),
        snapshot(1, 100),
        delta(1, 1, 99, 101, 98),
        delta(1, 2, 103, 104, 102),
    ];
    let error = replay_rpi_depth_records(&sequence_gap, 1_000).unwrap_err();
    assert!(error.contains("rpi record 3"), "{error}");
    assert!(error.contains("sequence"), "{error}");
}

#[test]
fn generation_transition_requires_a_new_snapshot_at_ordinal_zero() {
    let records = vec![
        generation(1, None),
        snapshot(1, 100),
        delta(1, 1, 99, 101, 98),
        generation(2, Some(1)),
        delta(2, 1, 199, 201, 198),
    ];
    let error = replay_rpi_depth_records(&records, 1_000).unwrap_err();
    assert!(error.contains("rpi record 4"), "{error}");
    assert!(error.contains("snapshot"), "{error}");
}

#[test]
fn replay_rejects_same_generation_state_after_loss() {
    let records = vec![
        generation(1, None),
        snapshot(1, 100),
        admission_loss(1, 1),
        delta(1, 1, 99, 101, 98),
    ];
    let error = replay_rpi_depth_records(&records, 1_000).unwrap_err();
    assert!(error.contains("rpi record 3"), "{error}");
    assert!(error.contains("revoked generation"), "{error}");
}

#[test]
fn replay_withholds_lost_book_and_recovers_only_from_a_newer_snapshot() {
    let lost = vec![generation(1, None), snapshot(1, 100), admission_loss(1, 1)];
    assert!(
        replay_rpi_depth_records(&lost, 1_000)
            .unwrap()
            .book
            .is_none()
    );

    let recovered = vec![
        generation(1, None),
        snapshot(1, 100),
        admission_loss(1, 1),
        generation(2, Some(1)),
        snapshot(2, 200),
    ];
    let replay = replay_rpi_depth_records(&recovered, 1_000).unwrap();
    assert_eq!(replay.book.unwrap().identity.source_generation, 2);
}

#[test]
fn persisted_ingress_delta_loss_revokes_the_replayed_generation() {
    let records = vec![
        generation(1, None),
        snapshot(1, 100),
        delta_admission_loss(1, 1),
    ];
    let bytes = encode_rpi_depth_segment(&records, 8 * 1024 * 1024).unwrap();
    let decoded = decode_rpi_depth_segment(&bytes, 8 * 1024 * 1024).unwrap();

    let replay = replay_rpi_depth_records(&decoded, 1_000).unwrap();

    assert!(replay.book.is_none());
    assert_eq!(replay.loss_records, 1);
}

#[test]
fn replay_rejects_observation_provenance_that_differs_from_generation_header() {
    let mut mismatched = snapshot(1, 100);
    let RpiDepthRecord::Observation(RpiDepthObservation::Snapshot(value)) = &mut mismatched else {
        unreachable!();
    };
    value
        .grid_provenance
        .as_mut()
        .unwrap()
        .metadata_fetch_time_us += 1;

    let error = replay_rpi_depth_records(&[generation(1, None), mismatched], 1_000).unwrap_err();
    assert!(error.contains("grid provenance"), "{error}");
}
