#![cfg(test)]
//! The direction layer reads its ladder and its fusion rule from bounded,
//! fingerprinted settings.
use crate::{OperationCandidate, OperationSettingsError};

fn rejected(text: &str) -> Option<OperationSettingsError> {
    OperationCandidate::parse(text).unwrap().validate().err()
}

fn out_of_range(key: &str) -> Option<OperationSettingsError> {
    Some(OperationSettingsError::OutOfRange(key.to_owned()))
}

#[test]
fn the_proposed_ladder_is_the_default_in_microseconds() {
    let ladder = OperationCandidate::default().direction.ladder;
    assert_eq!(ladder.thesis_us, 600_000_000);
    assert_eq!(
        ladder.context_us(),
        [1_200_000_000, 2_400_000_000, 4_800_000_000]
    );
    assert_eq!(ladder.risk_us(), [30_000_000, 60_000_000]);
    assert_eq!(ladder.timing_us(), [1_000_000, 5_000_000]);
    assert_eq!(OperationCandidate::default().validate(), Ok(()));
}

#[test]
fn a_ladder_rung_has_a_floor_and_a_ceiling_and_changes_the_fingerprint() {
    for (text, key) in [
        ("ladder.thesis_us = 59999999", "ladder.thesis_us"),
        (
            "ladder.context_long_us = 86400000001",
            "ladder.context_long_us",
        ),
        ("ladder.risk_fast_us = 999999", "ladder.risk_fast_us"),
        ("ladder.timing_fast_us = 99999", "ladder.timing_fast_us"),
        ("ladder.timing_slow_us = 60000001", "ladder.timing_slow_us"),
    ] {
        assert_eq!(rejected(text), out_of_range(key), "{text}");
    }
    let moved = OperationCandidate::parse("ladder.thesis_us = 300000000").unwrap();
    assert_ne!(
        moved.fingerprint(),
        OperationCandidate::default().fingerprint()
    );
    assert_eq!(OperationCandidate::parse(&moved.render()), Ok(moved));
}

#[test]
fn the_fusion_rule_reads_three_bounded_keys() {
    let text = OperationCandidate::default().render();
    for line in [
        "fusion.family_min_net = 0.1",
        "fusion.role_min_net = 0.1",
        "fusion.min_families = 2",
    ] {
        assert!(text.contains(line), "{line}");
    }
    for (text, key) in [
        ("fusion.family_min_net = 1.1", "fusion.family_min_net"),
        ("fusion.role_min_net = -0.1", "fusion.role_min_net"),
        ("fusion.role_min_net = NaN", "fusion.role_min_net"),
        ("fusion.min_families = 1", "fusion.min_families"),
        ("fusion.min_families = 9", "fusion.min_families"),
    ] {
        assert_eq!(rejected(text), out_of_range(key), "{text}");
    }
}
