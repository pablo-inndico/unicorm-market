//! Protocol fidelity regressions; no market arithmetic or external resources.
use super::{
    spec::{parse_gc, sections},
    *,
};
use v2_market_observation::LimitationSet;
fn bits(limits: &[L]) -> String {
    limits
        .iter()
        .fold(0u64, |bits, l| bits | (1u64 << (l.code() - 1)))
        .to_string()
}
fn unavailable() -> (String, Vec<String>) {
    let (raw, mut gc) = sections();
    let mut r = raw.split(',').map(str::to_owned).collect::<Vec<_>>();
    r[9] = "5".into();
    r[10] = bits(&[L::AdmissionLoss]);
    gc[11] = "5".into();
    gc[12] = bits(&[L::AdmissionLoss, L::SourceUnavailable]);
    gc[13] = "9".into();
    gc[14] = "0".into();
    gc[15] = "0".into();
    gc[27] = "0".into();
    (r.join(","), gc)
}
#[test]
fn raw_admission_loss_cannot_be_presented_as_numerical_warming() {
    let (raw, mut gc) = unavailable();
    let mut r = raw.split(',').map(str::to_owned).collect::<Vec<_>>();
    r[8] = "1".into();
    gc[16] = "1".into();
    gc[11] = "1".into();
    gc[13] = "2".into();
    gc[12] = bits(&[L::AdmissionLoss, L::NotComparablePeriod]);
    gc[27] = "1".into();
    for f in &mut gc[17..21] {
        *f = "0".into();
    }
    assert!(parse_gc(&r.join(","), &gc).is_err());
}
#[test]
fn limitations_match_the_exact_raw_plus_reason_set_without_spurious_known_flags() {
    let (raw, mut gc) = sections();
    gc[12] = bits(&[L::StaleInput]);
    assert!(parse_gc(&raw, &gc).is_err());
}
#[test]
fn suppressed_values_still_require_a_consecutive_retained_predecessor() {
    let (raw, mut gc) = unavailable();
    gc[18] = "299999999".into();
    assert!(parse_gc(&raw, &gc).is_err());
}
#[test]
fn real_microsecond_timestamps_and_large_revisions_keep_unit_columns_aligned() {
    let (raw, gc) = sections();
    let mut view = parse_gc(&raw, &gc).unwrap();
    view.previous.as_mut().unwrap().end_us = 1_800_000_000_000_000;
    view.previous.as_mut().unwrap().revision = u64::MAX;
    view.current.as_mut().unwrap().end_us = 1_800_000_300_000_000;
    let rows = lines(110, Some(&view));
    let column = |label: &str, unit: &str| {
        let row = rows
            .iter()
            .find(|r| r.spans.iter().any(|s| s.content.contains(label)))
            .unwrap();
        let text = row
            .spans
            .iter()
            .map(|s| s.content.as_ref())
            .collect::<String>();
        assert!(row.width() <= 110);
        text.rfind(unit).unwrap()
    };
    assert_eq!(
        column("Previous period", "us"),
        column("Change value", "ratio")
    );
    assert_eq!(
        column("Current period", "us"),
        column("Change value", "ratio")
    );
}

#[test]
fn explicit_exhaustion_keeps_precedence_over_raw_loss_and_its_exact_limitations() {
    let (raw, mut gc) = unavailable();
    gc[6] = "-".into();
    gc[13] = "8".into();
    gc[12] = bits(&[L::AdmissionLoss, L::ArithmeticOverflow]);
    let view = parse_gc(&raw, &gc).unwrap();
    assert_eq!(view.reason.code(), 8);
    assert!(view.value_bits.is_none());
    assert_eq!(LimitationSet::from_bits(gc[12].parse().unwrap()).len(), 2);
}
