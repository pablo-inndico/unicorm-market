#![cfg(test)]
//! The live reading settings: the share the winning side must hold and
//! the thresholds of the state of the move.
use crate::{OperationCandidate, OperationSettingsError};

fn rejected(text: &str) -> Option<OperationSettingsError> {
    OperationCandidate::parse(text).unwrap().validate().err()
}

fn out_of_range(key: &str) -> Option<OperationSettingsError> {
    Some(OperationSettingsError::OutOfRange(key.to_owned()))
}

#[test]
fn the_winning_side_share_is_a_bounded_fingerprinted_key() {
    let text = OperationCandidate::default().render();
    assert!(text.contains("fusion.min_side_share = 0.6"), "{text}");
    for text in [
        "fusion.min_side_share = 0.49",
        "fusion.min_side_share = 1.01",
    ] {
        assert_eq!(rejected(text), out_of_range("fusion.min_side_share"));
    }
    let moved = OperationCandidate::parse("fusion.min_side_share = 0.7").unwrap();
    assert_eq!(moved.validate(), Ok(()));
    assert_ne!(
        moved.fingerprint(),
        OperationCandidate::default().fingerprint()
    );
}

#[test]
fn the_state_of_the_move_reads_bounded_keys_and_never_vetoes_by_default() {
    let text = OperationCandidate::default().render();
    for line in [
        "move_state.continue_min = 0.2",
        "move_state.deteriorate_min = 0.2",
        "move_state.revert_min = 0.4",
        "move_state.veto = false",
    ] {
        assert!(text.contains(line), "{line}");
    }
    for key in ["continue_min", "deteriorate_min", "revert_min"] {
        let key = format!("move_state.{key}");
        assert_eq!(rejected(&format!("{key} = 1.01")), out_of_range(&key));
    }
    // A reversal is never easier to reach than a deterioration.
    assert_eq!(
        rejected("move_state.revert_min = 0.1"),
        out_of_range("move_state.revert_min")
    );
    let vetoing = OperationCandidate::parse("move_state.veto = true").unwrap();
    assert_eq!(vetoing.validate(), Ok(()));
    assert_ne!(
        vetoing.fingerprint(),
        OperationCandidate::default().fingerprint()
    );
}

#[test]
fn the_volume_filter_reads_bounded_keys_within_one_day() {
    let text = OperationCandidate::default().render();
    for line in [
        "volume.level_window_us = 86400000000",
        "volume.min_level_us = 1200000000",
        "volume.min_ratio = 0.5",
    ] {
        assert!(text.contains(line), "{line}");
    }
    for (text, key) in [
        (
            "volume.level_window_us = 86400000001",
            "volume.level_window_us",
        ),
        ("volume.min_level_us = 59999999", "volume.min_level_us"),
        ("volume.min_ratio = 10.1", "volume.min_ratio"),
        // The level cannot need more history than the window keeps.
        (
            "volume.min_level_us = 86400000000\nvolume.level_window_us = 3600000000",
            "volume.min_level_us",
        ),
    ] {
        assert_eq!(rejected(text), out_of_range(key), "{text}");
    }
    let off = OperationCandidate::parse("volume.min_ratio = 0").unwrap();
    assert_eq!(off.validate(), Ok(()));
    assert_ne!(
        off.fingerprint(),
        OperationCandidate::default().fingerprint()
    );
}

#[test]
fn the_zone_memory_is_one_day_at_most_and_a_hold_needs_absorbed_flow() {
    let text = OperationCandidate::default().render();
    assert!(text.contains("zones.memory_us = 86400000000"), "{text}");
    assert!(text.contains("zones.min_hold_quote = 50000.0"), "{text}");
    for (text, key) in [
        ("zones.memory_us = 86400000001", "zones.memory_us"),
        ("zones.memory_us = 599999999", "zones.memory_us"),
        ("zones.min_hold_quote = -1", "zones.min_hold_quote"),
    ] {
        assert_eq!(rejected(text), out_of_range(key), "{text}");
    }
    let shorter = OperationCandidate::parse("zones.memory_us = 21600000000").unwrap();
    assert_eq!(shorter.validate(), Ok(()));
    assert_ne!(
        shorter.fingerprint(),
        OperationCandidate::default().fingerprint()
    );
}

#[test]
fn structure_and_the_resting_entry_read_bounded_keys() {
    let text = OperationCandidate::default().render();
    for line in [
        "structure.zone_buffer_bps = 5.0",
        "structure.min_reward_risk_to_open = 1.5",
        "passive.timeout_us = 30000000",
        "passive.tick_quote = 0.1",
        "history.memory_us = 86400000000",
    ] {
        assert!(text.contains(line), "{line}");
    }
    for (text, key) in [
        (
            "structure.zone_buffer_bps = -0.1",
            "structure.zone_buffer_bps",
        ),
        (
            "structure.min_reward_risk_to_open = 10.1",
            "structure.min_reward_risk_to_open",
        ),
        // Below one a position would open to lose more than it can win.
        (
            "structure.min_reward_risk_to_open = 0.99",
            "structure.min_reward_risk_to_open",
        ),
        ("passive.timeout_us = 999999", "passive.timeout_us"),
        ("passive.tick_quote = 0", "passive.tick_quote"),
        // Never older than one day, never shorter than a thesis.
        ("history.memory_us = 86400000001", "history.memory_us"),
        ("history.memory_us = 599999999", "history.memory_us"),
    ] {
        assert_eq!(rejected(text), out_of_range(key), "{text}");
    }
    let loose = OperationCandidate::parse("structure.min_reward_risk_to_open = 1").unwrap();
    assert_eq!(loose.validate(), Ok(()));
    assert_ne!(
        loose.fingerprint(),
        OperationCandidate::default().fingerprint()
    );
}

#[test]
fn holding_slow_votes_is_off_by_default_and_fingerprinted() {
    let text = OperationCandidate::default().render();
    assert!(text.contains("fusion.hold_slow_votes = false"), "{text}");
    let held = OperationCandidate::parse("fusion.hold_slow_votes = true").unwrap();
    assert_eq!(held.validate(), Ok(()));
    assert_ne!(
        held.fingerprint(),
        OperationCandidate::default().fingerprint()
    );
}

#[test]
fn refill_strength_is_off_by_default_and_fingerprinted() {
    let text = OperationCandidate::default().render();
    assert!(text.contains("zones.refill_strength = false"), "{text}");
    let on = OperationCandidate::parse("zones.refill_strength = true").unwrap();
    assert_eq!(on.validate(), Ok(()));
    assert_ne!(
        on.fingerprint(),
        OperationCandidate::default().fingerprint()
    );
}

#[test]
fn the_absorb_brake_and_the_basis_level_are_off_by_default_and_fingerprinted() {
    let text = OperationCandidate::default().render();
    assert!(text.contains("zones.absorb_brake = false"), "{text}");
    assert!(text.contains("basis.baseline_us = 0"), "{text}");
    for key in ["zones.absorb_brake = true", "basis.baseline_us = 600000000"] {
        let on = OperationCandidate::parse(key).unwrap();
        assert_eq!(on.validate(), Ok(()));
        assert_ne!(
            on.fingerprint(),
            OperationCandidate::default().fingerprint()
        );
    }
    assert!(
        OperationCandidate::parse("basis.baseline_us = 99999999999999").is_err()
            || OperationCandidate::parse("basis.baseline_us = 99999999999999")
                .unwrap()
                .validate()
                .is_err()
    );
}

#[test]
fn the_exhaustion_brake_is_off_by_default_with_bounded_keys() {
    let text = OperationCandidate::default().render();
    assert!(text.contains("exhaustion.brake = false"), "{text}");
    assert!(text.contains("exhaustion.min_stretch = 4"), "{text}");
    let on = OperationCandidate::parse("exhaustion.brake = true").unwrap();
    assert_eq!(on.validate(), Ok(()));
    assert_ne!(
        on.fingerprint(),
        OperationCandidate::default().fingerprint()
    );
    let loose = OperationCandidate::parse("exhaustion.min_stretch = 0.5");
    assert!(loose.is_err() || loose.unwrap().validate().is_err());
}

#[test]
fn the_location_brake_is_off_by_default_with_bounded_keys() {
    let text = OperationCandidate::default().render();
    assert!(text.contains("location.brake = false"), "{text}");
    assert!(text.contains("location.edge_share = 0.2"), "{text}");
    let on = OperationCandidate::parse("location.brake = true").unwrap();
    assert_eq!(on.validate(), Ok(()));
    let wide = OperationCandidate::parse("location.edge_share = 0.9");
    assert!(wide.is_err() || wide.unwrap().validate().is_err());
}

#[test]
fn the_rejection_brake_is_off_by_default_with_bounded_keys() {
    let text = OperationCandidate::default().render();
    assert!(text.contains("rejection.brake = false"), "{text}");
    assert!(text.contains("rejection.memory_us = 180000000"), "{text}");
    let on = OperationCandidate::parse("rejection.brake = true").unwrap();
    assert_eq!(on.validate(), Ok(()));
}

#[test]
fn spent_walls_are_kept_and_the_history_gates_by_default() {
    let text = OperationCandidate::default().render();
    assert!(
        text.contains("structure.pass_spent_walls = false"),
        "{text}"
    );
    assert!(text.contains("history.gate = true"), "{text}");
    let changed =
        OperationCandidate::parse("structure.pass_spent_walls = true\nhistory.gate = false")
            .unwrap();
    assert_eq!(changed.validate(), Ok(()));
}
