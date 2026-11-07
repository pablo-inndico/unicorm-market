//! Complete old/new records retain their own numerical formula provenance.
use super::super::record::{ObservationRecord, decode_segment, encode_segment};
use super::*;
use v2_market_observation::{RpiExecutedReducer, RpiExecutedTrade, RpiReducerOutcome};
const OLD: &[u8] = include_bytes!("../../../../../fixtures/rpi-arithmetic-v1-metrics.bin");
fn old_record() -> ObservationRecord {
    let mut rows = decode_segment(OLD).unwrap();
    assert_eq!(rows.len(), 1);
    rows.pop().unwrap()
}
fn invalid_share_is_rejected(row: &ObservationRecord) {
    let mut bad = row.clone();
    bad.metrics[1].value = Some(2.0);
    assert!(encode_segment(&[bad]).is_err());
    let mut bytes = encode_segment(&[row.clone()]).unwrap();
    let value = row.metrics[1].value.unwrap().to_le_bytes();
    let offset = bytes.windows(8).rposition(|word| word == value).unwrap();
    bytes[offset..offset + 8].copy_from_slice(&2.0_f64.to_le_bytes());
    assert!(decode_segment(&bytes).is_err());
}
#[test]
fn actual_old_complete_record_preserves_v1_bytes_and_finite_cancellation_bits() {
    let row = old_record();
    assert_eq!(
        row.metrics[0].identity.formula,
        FormulaId::RpiExecutedQuantityV1
    );
    assert_eq!(
        row.metrics[1].identity.formula,
        FormulaId::RpiExecutedShareV1
    );
    assert_eq!(
        row.metrics[0].value.map(f64::to_bits),
        Some(0.25_f64.to_bits())
    );
    assert_eq!(
        row.metrics[1].value.map(f64::to_bits),
        Some(0.5_f64.to_bits())
    );
    assert_eq!(encode_segment(&[row.clone()]).unwrap(), OLD);
    invalid_share_is_rejected(&row);
}
#[test]
fn current_records_use_v2_and_mixed_pairs_cannot_cross_the_complete_record_boundary() {
    let old = old_record();
    let window = old.metrics[0].identity.window_us;
    let mut reducer = RpiExecutedReducer::new(window, 32).unwrap();
    for (sequence, time, total, non) in [
        (1, 1, 1e16, 0.0),
        (2, 2, 1.0, 0.0),
        (3, window + 1, 0.5, 0.25),
    ] {
        assert_eq!(
            reducer.apply(RpiExecutedTrade {
                sequence,
                receive_time_us: time,
                total_quantity: total,
                non_rpi_quantity: Some(non)
            }),
            RpiReducerOutcome::Applied
        );
    }
    let snapshot = reducer.snapshot();
    assert_eq!(snapshot.quantity.value, Some(1.25));
    assert_eq!(snapshot.share.value, Some(5.0 / 6.0));
    assert_eq!(
        snapshot.quantity.identity.formula,
        FormulaId::RpiExecutedQuantityV2
    );
    assert_eq!(
        snapshot.share.identity.formula,
        FormulaId::RpiExecutedShareV2
    );
    let current = ObservationRecord::with_metrics(
        old.observation,
        vec![snapshot.quantity, snapshot.share].into_boxed_slice(),
    );
    let bytes = encode_segment(&[current.clone()]).unwrap();
    assert_eq!(decode_segment(&bytes).unwrap(), vec![current.clone()]);
    invalid_share_is_rejected(&current);
    for index in 0..2 {
        let mut mixed = current.clone();
        mixed.metrics[index].identity.formula = old.metrics[index].identity.formula;
        assert!(encode_segment(&[mixed]).is_err());
    }
    let mut corrupt = bytes;
    let suffix = corrupt
        .windows(2)
        .rposition(|value| value == b"M1")
        .unwrap();
    corrupt[suffix + 5..suffix + 7]
        .copy_from_slice(&FormulaId::RpiExecutedQuantityV1.code().to_le_bytes());
    assert!(decode_segment(&corrupt).is_err());
}
