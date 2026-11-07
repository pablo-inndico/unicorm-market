#![cfg(feature = "roadmap-5e")]

use v2_market_dataset::{
    RpiDepthGenerationMetadata, RpiDepthGenerationReason, RpiDepthGenerationRecord,
    RpiDepthQualityRecord, RpiDepthRecord, decode_rpi_depth_segment, encode_rpi_depth_segment,
};
use v2_market_observation::{
    IdentityProvenance, LimitationCode, LimitationSet, MarketFamily, PairIdentity,
    RpiDepthAvailability, RpiDepthDelta, RpiDepthGridEndpoint, RpiDepthGridFilter,
    RpiDepthGridProvenance, RpiDepthLossCause, RpiDepthLossLineage, RpiDepthObservation,
    RpiDepthQualitySnapshot, RpiDepthSnapshot, SourceIdentity, SourceRoute, VenueId,
};
use v2_runtime_core::{ExactBookLevel, InstrumentGrid, PriceTicks, QuantityLots};

const MAX_SEGMENT_BYTES: usize = 8 * 1024 * 1024;

fn identity(generation: u64) -> SourceIdentity {
    SourceIdentity::new(
        VenueId::Binance,
        MarketFamily::UsdM,
        PairIdentity::new("BTCUSDT").unwrap(),
        SourceRoute::RpiDepth,
        IdentityProvenance::PayloadVerified,
        generation,
        7,
        0xfeed_beef,
    )
}

fn grid() -> InstrumentGrid {
    InstrumentGrid::from_increments("0.10", "0.001").unwrap()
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

fn generation_metadata(generation: u64) -> RpiDepthGenerationMetadata {
    RpiDepthGenerationMetadata::Exact {
        grid: grid(),
        provenance: grid_provenance(generation),
    }
}

fn levels(count: usize, start: i64) -> Vec<ExactBookLevel> {
    (0..count)
        .map(|index| ExactBookLevel {
            price: PriceTicks(start + index as i64),
            quantity: QuantityLots(index as i64 + 1),
        })
        .collect()
}

fn snapshot(generation: u64, update: u64, level_count: usize) -> RpiDepthSnapshot {
    RpiDepthSnapshot {
        identity: identity(generation),
        last_update_id: update,
        event_time_us: 1_000,
        transaction_time_us: 990,
        transport_receive_time_us: 1_010,
        admission_time_us: 1_020,
        apply_ordinal: 0,
        grid: grid(),
        grid_provenance: Some(grid_provenance(generation)),
        bids: levels(level_count, 1_000),
        asks: levels(level_count, 3_000),
        provider_hides_crossed_levels: true,
    }
}

fn delta(generation: u64, ordinal: u64, previous: u64, final_id: u64) -> RpiDepthDelta {
    RpiDepthDelta {
        identity: identity(generation),
        event_time_us: 1_100 + ordinal,
        transaction_time_us: 1_090 + ordinal,
        first_update_id: previous + 1,
        final_update_id: final_id,
        previous_final_update_id: previous,
        transport_receive_time_us: 1_110 + ordinal,
        admission_time_us: 1_120 + ordinal,
        apply_ordinal: ordinal,
        grid: grid(),
        grid_provenance: Some(grid_provenance(generation)),
        bids: levels(2, 4_000),
        asks: levels(2, 5_000),
    }
}

fn quality(generation: u64, ordinal: u64) -> RpiDepthQualityRecord {
    RpiDepthQualityRecord {
        identity: identity(generation),
        measured_at_us: 1_200,
        apply_ordinal: ordinal,
        quality: RpiDepthQualitySnapshot {
            availability: RpiDepthAvailability::Ready,
            source_generation: generation,
            freshness_age_us: Some(90),
            continuous: true,
            retained_bid_levels: 1_000,
            retained_ask_levels: 1_000,
            bid_depth_coverage_bps: 10_000,
            ask_depth_coverage_bps: 10_000,
            join_skew_us: Some(5),
            join_ready: true,
            recovery_count: 2,
            limitations: LimitationSet::from_codes([LimitationCode::StaleInput]),
        },
    }
}

#[test]
fn dedicated_codec_round_trips_dynamic_rpi_records_and_exact_causal_identity() {
    let loss = RpiDepthLossLineage {
        cause: RpiDepthLossCause::SequenceGap,
        expected_previous_u: Some(101),
        observed_pu: Some(102),
        observed_first_u: Some(103),
        observed_final_u: Some(104),
        snapshot_update_id: Some(100),
        source_generation: 1,
        apply_ordinal: 2,
        transport_receive_time_us: 1_112,
        admission_time_us: 1_122,
    };
    let records = vec![
        RpiDepthRecord::Generation(RpiDepthGenerationRecord {
            identity: identity(1),
            previous_generation: None,
            transition_time_us: 1_000,
            reason: RpiDepthGenerationReason::Started,
            metadata: generation_metadata(1),
        }),
        RpiDepthRecord::Observation(RpiDepthObservation::Snapshot(snapshot(1, 100, 1_000))),
        RpiDepthRecord::Observation(RpiDepthObservation::Delta(delta(1, 1, 100, 101))),
        RpiDepthRecord::Loss(loss),
        RpiDepthRecord::Quality(quality(1, 1)),
        RpiDepthRecord::Generation(RpiDepthGenerationRecord {
            identity: identity(2),
            previous_generation: Some(1),
            transition_time_us: 2_000,
            reason: RpiDepthGenerationReason::Recovery,
            metadata: generation_metadata(2),
        }),
        RpiDepthRecord::Observation(RpiDepthObservation::Snapshot(snapshot(2, 200, 1))),
    ];

    let encoded = encode_rpi_depth_segment(&records, MAX_SEGMENT_BYTES).unwrap();
    let decoded = decode_rpi_depth_segment(&encoded, MAX_SEGMENT_BYTES).unwrap();
    assert_eq!(decoded, records);
}

#[test]
fn generation_header_round_trips_exact_grid_and_exchange_info_provenance() {
    let record = RpiDepthRecord::Generation(RpiDepthGenerationRecord {
        identity: identity(7),
        previous_generation: Some(6),
        transition_time_us: 7_000,
        reason: RpiDepthGenerationReason::Recovery,
        metadata: generation_metadata(7),
    });

    let bytes = encode_rpi_depth_segment(&[record.clone()], MAX_SEGMENT_BYTES).unwrap();
    let decoded = decode_rpi_depth_segment(&bytes, MAX_SEGMENT_BYTES).unwrap();

    assert_eq!(decoded, vec![record]);
    let RpiDepthRecord::Generation(header) = &decoded[0] else {
        panic!("generation header");
    };
    assert_eq!(header.metadata, generation_metadata(7));
}

#[test]
fn ingress_rejected_delta_loss_round_trips_without_inventing_owner_state() {
    let loss = RpiDepthLossLineage {
        cause: RpiDepthLossCause::AdmissionByteLimit,
        expected_previous_u: None,
        observed_pu: Some(100),
        observed_first_u: Some(101),
        observed_final_u: Some(102),
        snapshot_update_id: None,
        source_generation: 1,
        apply_ordinal: 2,
        transport_receive_time_us: 1_112,
        admission_time_us: 1_122,
    };

    let encoded =
        encode_rpi_depth_segment(&[RpiDepthRecord::Loss(loss)], MAX_SEGMENT_BYTES).unwrap();
    let decoded = decode_rpi_depth_segment(&encoded, MAX_SEGMENT_BYTES).unwrap();

    assert_eq!(decoded, vec![RpiDepthRecord::Loss(loss)]);
}

#[test]
fn current_writer_rejects_missing_or_legacy_grid_provenance() {
    let mut missing = snapshot(1, 100, 1);
    missing.grid_provenance = None;
    let error = encode_rpi_depth_segment(
        &[RpiDepthRecord::Observation(RpiDepthObservation::Snapshot(
            missing,
        ))],
        MAX_SEGMENT_BYTES,
    )
    .unwrap_err();
    assert!(error.contains("provenance"), "{error}");

    let legacy = RpiDepthRecord::Generation(RpiDepthGenerationRecord {
        identity: identity(1),
        previous_generation: None,
        transition_time_us: 1_000,
        reason: RpiDepthGenerationReason::Started,
        metadata: RpiDepthGenerationMetadata::LegacyUnavailable,
    });
    let error = encode_rpi_depth_segment(&[legacy], MAX_SEGMENT_BYTES).unwrap_err();
    assert!(error.contains("provenance"), "{error}");
}

#[test]
fn dedicated_codec_rejects_unknown_version_truncation_and_byte_overflow() {
    let records = [RpiDepthRecord::Observation(RpiDepthObservation::Snapshot(
        snapshot(1, 100, 1),
    ))];
    let encoded = encode_rpi_depth_segment(&records, MAX_SEGMENT_BYTES).unwrap();

    let mut unknown_version = encoded.clone();
    unknown_version[8..12].copy_from_slice(&u32::MAX.to_le_bytes());
    assert!(
        decode_rpi_depth_segment(&unknown_version, MAX_SEGMENT_BYTES)
            .unwrap_err()
            .contains("schema")
    );
    assert!(decode_rpi_depth_segment(&encoded[..encoded.len() - 1], MAX_SEGMENT_BYTES).is_err());
    assert!(encode_rpi_depth_segment(&records, 32).is_err());
    assert!(decode_rpi_depth_segment(&encoded, 32).is_err());
}
