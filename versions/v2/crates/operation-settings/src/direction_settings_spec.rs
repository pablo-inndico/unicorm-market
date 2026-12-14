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

#[test]
fn the_zone_map_and_the_scoreboard_read_bounded_keys() {
    let text = OperationCandidate::default().render();
    for line in [
        "zones.min_strength = 0.5",
        "zones.max_distance_bps = 200.0",
        "zones.valid_for_us = 30000000",
        "scoreboard.short_horizon_us = 300000000",
        "scoreboard.mid_horizon_us = 600000000",
        "scoreboard.long_horizon_us = 1200000000",
        "scoreboard.control_period_us = 60000000",
    ] {
        assert!(text.contains(line), "{line}");
    }
    for (text, key) in [
        ("zones.min_strength = 0", "zones.min_strength"),
        ("zones.max_distance_bps = 0.5", "zones.max_distance_bps"),
        ("zones.valid_for_us = 99999", "zones.valid_for_us"),
        (
            "scoreboard.short_horizon_us = 999999",
            "scoreboard.short_horizon_us",
        ),
        (
            "scoreboard.long_horizon_us = 86400000001",
            "scoreboard.long_horizon_us",
        ),
        (
            "scoreboard.control_period_us = 999999",
            "scoreboard.control_period_us",
        ),
    ] {
        assert_eq!(rejected(text), out_of_range(key), "{text}");
    }
}

#[test]
fn the_direction_mode_is_off_by_default_and_has_exactly_two_values() {
    use crate::DirectionMode;
    let default = OperationCandidate::default();
    assert_eq!(default.direction.host.mode, DirectionMode::Off);
    assert!(default.render().contains("direction.mode = off"));
    let measuring = OperationCandidate::parse("direction.mode = measure").unwrap();
    assert_eq!(measuring.direction.host.mode, DirectionMode::Measure);
    assert_eq!(measuring.validate(), Ok(()));
    assert_ne!(measuring.fingerprint(), default.fingerprint());
    for other in ["act", "live", "real", "on", "Measure", ""] {
        let text = ["direction.mode = ", other].concat();
        let invalid = OperationSettingsError::InvalidValue("direction.mode".to_owned());
        assert_eq!(
            OperationCandidate::parse(&text).err(),
            Some(invalid),
            "{other}"
        );
    }
}

#[test]
fn the_host_reads_its_band_width_and_log_size_from_bounded_keys() {
    let host = OperationCandidate::default().direction.host;
    assert_eq!(host.band_width_bps, 5.0);
    assert_eq!(host.log_capacity, 4_096);
    for (text, key) in [
        (
            "direction.band_width_bps = 0.05",
            "direction.band_width_bps",
        ),
        ("direction.log_capacity = 15", "direction.log_capacity"),
    ] {
        assert_eq!(rejected(text), out_of_range(key), "{text}");
    }
}

#[test]
fn the_rolling_state_of_the_host_is_bounded_by_validated_keys() {
    let host = OperationCandidate::default().direction.host;
    assert_eq!(host.grid_step_us, 1_000_000);
    assert_eq!(host.grid_capacity, 6_000);
    assert_eq!(host.event_capacity, 8_192);
    assert_eq!(host.band_capacity, 512);
    assert_eq!(host.min_coverage, 0.9);
    for (text, key) in [
        ("direction.grid_step_us = 99999", "direction.grid_step_us"),
        ("direction.grid_capacity = 63", "direction.grid_capacity"),
        ("direction.event_capacity = 63", "direction.event_capacity"),
        ("direction.band_capacity = 7", "direction.band_capacity"),
        ("direction.min_coverage = 1.01", "direction.min_coverage"),
    ] {
        assert_eq!(rejected(text), out_of_range(key), "{text}");
    }
}

#[test]
fn the_staleness_of_the_book_has_one_key_and_it_belongs_to_the_intake() {
    use crate::OperationSettingsError;
    let duplicate = OperationCandidate::parse("direction.book_stale_after_us = 2000000");
    assert!(matches!(
        duplicate,
        Err(OperationSettingsError::UnknownKey(_))
    ));
    let intake = OperationCandidate::parse("intake.book_stale_after_us = 2000000").unwrap();
    assert_eq!(intake.intake.book_stale_after_us, 2_000_000);
}

#[test]
fn the_fusion_asks_for_a_bounded_number_of_agreeing_context_rungs() {
    let fusion = OperationCandidate::default().direction.fusion;
    assert_eq!(fusion.min_context_rungs, 2);
    let one = OperationCandidate::parse("fusion.min_context_rungs = 1").unwrap();
    assert_eq!(one.direction.fusion.min_context_rungs, 1);
    for text in [
        "fusion.min_context_rungs = 0",
        "fusion.min_context_rungs = 4",
    ] {
        assert_eq!(
            rejected(text),
            out_of_range("fusion.min_context_rungs"),
            "{text}"
        );
    }
}

#[test]
fn a_slow_window_is_confirmed_part_by_part_under_bounded_keys() {
    let ladder = OperationCandidate::default().direction.ladder;
    assert_eq!(ladder.persistence_parts, 4);
    assert_eq!(ladder.persistence_min_parts, 3);
    assert_eq!(ladder.persistence_min_share, 0.25);
    for (text, key) in [
        ("ladder.persistence_parts = 1", "ladder.persistence_parts"),
        ("ladder.persistence_parts = 17", "ladder.persistence_parts"),
        (
            "ladder.persistence_min_parts = 0",
            "ladder.persistence_min_parts",
        ),
        (
            "ladder.persistence_min_share = 1.01",
            "ladder.persistence_min_share",
        ),
    ] {
        assert_eq!(rejected(text), out_of_range(key), "{text}");
    }
}

#[test]
fn a_ladder_that_cannot_work_is_refused_when_the_file_is_loaded() {
    // The defaults agree with each other.
    assert!(OperationCandidate::default().validate().is_ok());
    for (text, key) in [
        // The grid holds 6000 s by default; the longest rung asks for 7200.
        (
            "ladder.context_long_us = 7200000000",
            "direction.grid_capacity",
        ),
        ("direction.grid_capacity = 4801", "direction.grid_capacity"),
        ("direction.grid_step_us = 500000", "direction.grid_capacity"),
        (
            "ladder.context_short_us = 540000000",
            "ladder.context_short_us",
        ),
        (
            "ladder.context_mid_us = 1200000000",
            "ladder.context_mid_us",
        ),
        (
            "ladder.context_long_us = 2400000000",
            "ladder.context_long_us",
        ),
        ("ladder.risk_slow_us = 600000000", "ladder.risk_slow_us"),
        ("ladder.thesis_us = 60000000", "ladder.risk_slow_us"),
        (
            "ladder.persistence_min_parts = 5",
            "ladder.persistence_min_parts",
        ),
    ] {
        assert_eq!(rejected(text), out_of_range(key), "{text}");
    }
    // A grid that holds the longest rung and two steps is enough.
    let enough = "direction.grid_capacity = 4802";
    assert!(
        OperationCandidate::parse(enough)
            .unwrap()
            .validate()
            .is_ok()
    );
    let finer = "direction.grid_step_us = 500000\ndirection.grid_capacity = 9602";
    assert!(OperationCandidate::parse(finer).unwrap().validate().is_ok());
}

#[test]
fn the_wall_test_is_off_by_default_and_reads_bounded_keys() {
    let text = OperationCandidate::default().render();
    for line in [
        "wall.enabled = false",
        "wall.wait_us = 300000000",
        "wall.push_multiple = 5.0",
        "wall.rate_window_us = 1800000000",
        "wall.absorb_refill = 1.0",
        "wall.from_thesis = false",
        "wall.from_push = false",
    ] {
        assert!(text.contains(line), "{line}");
    }
    for (text, key) in [
        ("wall.wait_us = 9999999", "wall.wait_us"),
        ("wall.push_multiple = 0.5", "wall.push_multiple"),
        ("wall.rate_window_us = 59999999", "wall.rate_window_us"),
        ("wall.absorb_refill = -1", "wall.absorb_refill"),
    ] {
        assert_eq!(rejected(text), out_of_range(key), "{text}");
    }
}
