//! Codec characterization is frozen before changing allocation/admission order.
use super::*;
use sha2::{Digest, Sha256};
use v2_market_observation::{
    LimitationCode, LimitationSet, RpiDepthAvailability, RpiDepthQualitySnapshot,
};

fn fixtures() -> Vec<(&'static str, RpiDepthRecord)> {
    let s = settings();
    let RpiDepthRecord::Observation(RpiDepthObservation::Snapshot(mut snap)) = snapshot(&s) else {
        unreachable!()
    };
    let pair = PairIdentity::new("ABCDEFGHIJKLMNOPQRSTUVWX").unwrap();
    snap.identity.pair = pair;
    snap.grid_provenance.as_mut().unwrap().symbol = pair;
    snap.bids = (0..1000)
        .map(|n| ExactBookLevel {
            price: PriceTicks(10000 - n),
            quantity: QuantityLots(1),
        })
        .collect();
    snap.asks = (0..1000)
        .map(|n| ExactBookLevel {
            price: PriceTicks(20000 + n),
            quantity: QuantityLots(1),
        })
        .collect();
    let delta = RpiDepthDelta {
        identity: snap.identity,
        event_time_us: 1100,
        transaction_time_us: 1090,
        first_update_id: 100,
        final_update_id: 101,
        previous_final_update_id: 99,
        transport_receive_time_us: 1110,
        admission_time_us: 1120,
        apply_ordinal: 1,
        grid: snap.grid,
        grid_provenance: snap.grid_provenance,
        bids: (0..2000)
            .map(|n| ExactBookLevel {
                price: PriceTicks(10000 - n),
                quantity: QuantityLots(0),
            })
            .collect(),
        asks: (0..2000)
            .map(|n| ExactBookLevel {
                price: PriceTicks(20000 + n),
                quantity: QuantityLots(1),
            })
            .collect(),
    };
    let RpiDepthRecord::Generation(mut generation) = transition(&s, 1) else {
        unreachable!()
    };
    generation.identity = snap.identity;
    let RpiDepthGenerationMetadata::Exact { provenance, .. } = &mut generation.metadata else {
        unreachable!()
    };
    provenance.symbol = pair;
    let quality = super::super::RpiDepthQualityRecord {
        identity: snap.identity,
        measured_at_us: 1120,
        apply_ordinal: 1,
        quality: RpiDepthQualitySnapshot {
            availability: RpiDepthAvailability::Ready,
            source_generation: 1,
            freshness_age_us: Some(10),
            continuous: true,
            retained_bid_levels: 1000,
            retained_ask_levels: 1000,
            bid_depth_coverage_bps: 10000,
            ask_depth_coverage_bps: 10000,
            join_skew_us: Some(0),
            join_ready: true,
            recovery_count: 0,
            limitations: LimitationSet::from_codes(LimitationCode::ALL),
        },
    };
    vec![
        ("generation", RpiDepthRecord::Generation(generation)),
        ("small_snapshot", snapshot(&s)),
        (
            "maximum_snapshot",
            RpiDepthRecord::Observation(RpiDepthObservation::Snapshot(snap)),
        ),
        (
            "maximum_delta",
            RpiDepthRecord::Observation(RpiDepthObservation::Delta(delta)),
        ),
        (
            "loss",
            RpiDepthRecord::Loss(v2_market_observation::RpiDepthLossLineage {
                cause: v2_market_observation::RpiDepthLossCause::InvalidSnapshot,
                expected_previous_u: None,
                observed_pu: None,
                observed_first_u: None,
                observed_final_u: None,
                snapshot_update_id: Some(100),
                source_generation: 1,
                apply_ordinal: 0,
                transport_receive_time_us: 1010,
                admission_time_us: 1020,
            }),
        ),
        ("maximum_quality", RpiDepthRecord::Quality(quality)),
    ]
}

#[test]
fn every_variant_has_stable_bytes_and_exact_round_trip() {
    for (label, record) in fixtures() {
        let plan = super::super::record::encoding_plan(&record).unwrap();
        let row = super::super::record::encode_rpi_depth_row(&record).unwrap();
        assert_eq!(
            (row.len(), row.capacity()),
            (plan.encoded_bytes, plan.encoded_bytes)
        );
        assert_eq!(
            super::super::record::decode_rpi_depth_row(&row).unwrap(),
            record
        );
        println!(
            "RPI_ROW_GOLDEN {label} len={} sha256={:x}",
            row.len(),
            Sha256::digest(&row)
        );
    }
}

#[test]
fn malformed_and_oversized_rows_keep_byte_loss_precedence_when_items_are_full() {
    let root = std::env::temp_dir().join(format!("v2-rpi-precedence-{}", std::process::id()));
    let s = settings();
    let base = BaseCaptureRunId::new("precedence").unwrap();
    let config = RpiDepthRecorderConfig {
        item_capacity: 1,
        byte_capacity: 16384,
        segment_max_bytes: 4096,
        retention_segments: 2,
        loss_lineage_capacity: 8,
    };
    let (recorder, gate) =
        RpiDepthRecorder::start_with_blocked_worker(root.clone(), s.clone(), base.clone(), config)
            .unwrap();
    let accepted = transition(&s, 1);
    let first = recorder.try_record(accepted.clone(), s.clone());
    let RpiDepthRecord::Observation(RpiDepthObservation::Snapshot(mut malformed)) = snapshot(&s)
    else {
        unreachable!()
    };
    malformed.bids[0].quantity.0 = -1;
    let invalid = recorder.try_record(
        RpiDepthRecord::Observation(RpiDepthObservation::Snapshot(malformed)),
        s.clone(),
    );
    let large = fixtures()
        .into_iter()
        .find(|(label, _)| *label == "maximum_snapshot")
        .unwrap()
        .1;
    let oversized = recorder.try_record(large, s.clone());
    let full = recorder.try_record(transition(&s, 2), s.clone());
    gate.release();
    recorder.close().unwrap();
    let capture = read_rpi_depth_capture(&root, &base, s.revision(), s.fingerprint()).unwrap();
    fs::remove_dir_all(root).unwrap();
    assert_eq!(first, RpiDepthRecorderAdmission::Accepted);
    assert_eq!(
        [invalid, oversized, full],
        [RpiDepthRecorderAdmission::Full; 3]
    );
    assert_eq!(capture.records, vec![accepted]);
    let causes: Vec<_> = capture.losses.iter().map(|loss| loss.cause).collect();
    assert_eq!(
        causes,
        [
            RpiDepthRecorderLossCause::ByteLimit,
            RpiDepthRecorderLossCause::ByteLimit,
            RpiDepthRecorderLossCause::ItemLimit
        ]
    );
}

#[test]
fn cold_buffer_budget_rejects_smaller_totals_and_equal_totals_have_no_row_credit() {
    let root = std::env::temp_dir().join(format!("v2-rpi-cold-budget-{}", std::process::id()));
    let s = settings();
    let base = BaseCaptureRunId::new("cold-budget").unwrap();
    let mut config = RpiDepthRecorderConfig {
        item_capacity: 8,
        byte_capacity: 4095,
        segment_max_bytes: 4096,
        retention_segments: 2,
        loss_lineage_capacity: 8,
    };
    assert!(RpiDepthRecorder::start(root.clone(), s.clone(), base.clone(), config).is_err());
    config.byte_capacity = 4096;
    let recorder = RpiDepthRecorder::start(root.clone(), s.clone(), base.clone(), config).unwrap();
    let result = recorder.try_record(transition(&s, 1), s.clone());
    let pressure = recorder.pressure();
    recorder.close().unwrap();
    let capture = read_rpi_depth_capture(&root, &base, s.revision(), s.fingerprint()).unwrap();
    fs::remove_dir_all(root).unwrap();
    assert_eq!(result, RpiDepthRecorderAdmission::Full);
    assert_eq!((pressure.depth, pressure.retained_bytes), (0, 0));
    assert_eq!(
        capture.losses[0].cause,
        RpiDepthRecorderLossCause::ByteLimit
    );
}

#[test]
fn encoding_failure_and_disconnected_send_roll_back_each_reservation_once() {
    use super::super::writer_state::{RecorderMessage, RecorderState};
    let state = RecorderState::new(RpiDepthRecorderConfig {
        item_capacity: 8,
        byte_capacity: 8192,
        segment_max_bytes: 4096,
        retention_segments: 2,
        loss_lineage_capacity: 8,
    });
    let s = settings();
    let RpiDepthRecord::Generation(mut unsupported) = transition(&s, 1) else {
        unreachable!()
    };
    unsupported.metadata = RpiDepthGenerationMetadata::LegacyUnavailable;
    // Exercise rollback after an encoder error, independently of earlier preflight rejection.
    let charge = 256 + std::mem::size_of::<RecorderMessage>() + 4;
    let permit = state
        .reserve_record(RpiDepthRecord::Generation(unsupported), charge, 0)
        .unwrap_or_else(|_| panic!("control fits"));
    assert!(super::super::record::encode_prevalidated_row(permit.record(), 256).is_err());
    drop(permit);
    assert_eq!(
        (
            state.pressure(true).depth,
            state.pressure(true).retained_bytes
        ),
        (0, 0)
    );
    let record = transition(&s, 1);
    let plan = super::super::record::encoding_plan(&record).unwrap();
    let charge = plan.encoded_bytes + std::mem::size_of::<RecorderMessage>() + 4;
    let mut permit = state
        .reserve_record(record, charge, 0)
        .unwrap_or_else(|_| panic!("control fits"));
    let row =
        super::super::record::encode_prevalidated_row(permit.record(), plan.encoded_bytes).unwrap();
    permit.release_input();
    let (sender, receiver) = std::sync::mpsc::sync_channel(1);
    drop(receiver);
    let result = sender.try_send(RecorderMessage {
        row,
        charge,
        admission_time_us: 1000,
        flush_before: true,
    });
    assert!(result.is_err());
    drop(result);
    drop(permit);
    assert_eq!(
        (
            state.pressure(true).depth,
            state.pressure(true).retained_bytes
        ),
        (0, 0)
    );
}

#[test]
fn unknown_quality_bits_are_rejected_before_encoding() {
    let (_, RpiDepthRecord::Quality(mut quality)) = fixtures().pop().unwrap() else {
        unreachable!()
    };
    quality.quality.limitations = LimitationSet::from_bits(u64::MAX);
    assert!(quality.quality.limitations.len() > quality.quality.limitations.iter().count());
    assert!(
        super::super::record::encode_rpi_depth_row(&RpiDepthRecord::Quality(quality)).is_err(),
        "unknown quality bits must not emit a count larger than the encoded known codes"
    );
}
