use super::*;
fn exhausted_fraction_signed_zero_omission(long: bool) {
    use crate::observation_pipeline::status::encode_operator_appendix as encode;
    use v2_market_observation::positioning::{
        change::ChangeReason, change_qualification::ChangeQualification,
    };
    let mut snapshot = publication_case(false, false, false, false);
    let raw = snapshot.global_account.as_mut().unwrap();
    let d = &mut raw.latest.as_mut().unwrap().details;
    if long {
        d.long_account_fraction = 0.0;
    } else {
        d.short_account_fraction = 0.0;
    }
    let change = snapshot.global_account_change.as_mut().unwrap();
    change.series.current.as_mut().unwrap().fact = raw.latest.unwrap();
    change.series.reason = ChangeReason::Exhausted;
    change.series.value = None;
    change.reason = ChangeQualification::Numerical(ChangeReason::Exhausted);
    change.availability = ObservationAvailability::Unavailable;
    change
        .limitations
        .insert(LimitationCode::ArithmeticOverflow);
    let d = &mut change.series.current.as_mut().unwrap().fact.details;
    if long {
        d.long_account_fraction = -0.0;
    } else {
        d.short_account_fraction = -0.0;
    }
    let mut baseline = snapshot.clone();
    baseline.global_account_change = None;
    baseline.global_account_publication_gate = None;
    assert_eq!(
        encode(&snapshot, None, usize::MAX),
        encode(&baseline, None, usize::MAX)
    );
}
#[test]
fn exhaustion_omits_gc1_when_only_long_fraction_signed_zero_bits_differ() {
    exhausted_fraction_signed_zero_omission(true);
}
#[test]
fn exhaustion_omits_gc1_when_only_short_fraction_signed_zero_bits_differ() {
    exhausted_fraction_signed_zero_omission(false);
}
#[test]
fn gc1_is_optional_strict_and_preserves_old_bytes_on_budget_or_unrepresentable_exhaustion() {
    use crate::observation_pipeline::status::encode_operator_appendix as encode;
    use v2_market_observation::positioning::{
        change::ChangeReason, change_qualification::ChangeQualification,
    };
    let snapshot = publication_case(false, false, false, false);
    let mut old = snapshot.clone();
    old.global_account_change = None;
    old.global_account_publication_gate = None;
    let baseline = encode(&old, None, usize::MAX).unwrap();
    let old_size: usize = baseline.split(':').nth(1).unwrap().parse().unwrap();
    let full = encode(&snapshot, None, usize::MAX).unwrap();
    let hex = full.split(':').nth(2).unwrap().as_bytes();
    let bytes = hex
        .chunks_exact(2)
        .map(|v| u8::from_str_radix(std::str::from_utf8(v).unwrap(), 16).unwrap())
        .collect::<Vec<_>>();
    let text = String::from_utf8(bytes).unwrap();
    let fields = text
        .split(';')
        .find(|s| s.starts_with("gc1,"))
        .expect("GC1 section")
        .split(',')
        .collect::<Vec<_>>();
    assert_eq!(fields.len(), 28);
    assert_eq!(
        (fields[6], fields[14], fields[26], fields[27]),
        ("2", "1", "0", "1")
    );
    assert_eq!(encode(&snapshot, None, old_size).unwrap(), baseline);
    assert!(encode(&snapshot, None, old_size - 1).is_none());
    let mut exhausted = snapshot.clone();
    let change = exhausted.global_account_change.as_mut().unwrap();
    change.series.reason = ChangeReason::Exhausted;
    change.series.distinct_periods = 0;
    change.series.value = None;
    change.reason = ChangeQualification::Numerical(ChangeReason::Exhausted);
    change.availability = ObservationAvailability::Unavailable;
    change
        .limitations
        .insert(LimitationCode::ArithmeticOverflow);
    assert_eq!(encode(&exhausted, None, usize::MAX).unwrap(), baseline);
    let change = exhausted.global_account_change.as_mut().unwrap();
    change.series.distinct_periods = 2;
    let current = change.series.current.as_mut().unwrap();
    current.fact.details.long_short_ratio = 1.0;
    assert_eq!(encode(&exhausted, None, usize::MAX).unwrap(), baseline);
    let mut missing = snapshot;
    missing.global_account_publication_gate = None;
    assert_eq!(encode(&missing, None, usize::MAX).unwrap(), baseline);
}
