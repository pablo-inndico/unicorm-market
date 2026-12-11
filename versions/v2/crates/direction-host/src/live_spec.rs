//! Every measurement carries the live picture: the agreement of the slow
//! votes, the state of the move and the raw readings, side or no side.
use v2_entry_signals::{Direction, MoveLabel};

use crate::measure_spec::measured;
use crate::scenario_spec::sustained;
use crate::{Call, Measurement};

fn first_side(records: &[Measurement]) -> &Measurement {
    let sided = |record: &&Measurement| matches!(record.call(), Call::Side { .. });
    records.iter().find(sided).expect("the trend names a side")
}

#[test]
fn a_named_side_holds_its_share_of_the_slow_votes_and_the_mirror_swaps_it() {
    let (long, short) = (first_side(sustained(1.0)), first_side(sustained(-1.0)));
    let (up, down) = (long.agreement(), short.agreement());
    assert!(up.long_share() >= 0.6 && up.thesis_net().unwrap() > 0.0);
    assert!((up.long_share() - down.short_share()).abs() < 1e-9);
    assert!((up.conflict() - down.conflict()).abs() < 1e-9);
    assert!(up.context_for() > 0.0 && up.context_against() == 0.0);
    assert_eq!(long.move_state().direction(), Some(Direction::Up));
    assert_eq!(short.move_state().direction(), Some(Direction::Down));
    assert_eq!(long.move_state().label(), short.move_state().label());
}

#[test]
fn the_numbers_are_there_before_any_side_is_named() {
    // Past the thesis warm-up and before the context agrees: no side yet.
    let unsided = |record: &&Measurement| {
        !matches!(record.call(), Call::Side { .. }) && record.agreement().thesis_net().is_some()
    };
    let record = sustained(1.0).iter().find(unsided).expect("a no-trade");
    let reading = record.agreement();
    assert!(reading.long_share() > reading.short_share());
    assert!(reading.long_share() + reading.short_share() > 0.99);
    assert_eq!(
        record.move_state().settings_fingerprint(),
        record.settings_fingerprint()
    );
}

#[test]
fn the_picture_states_the_basis_and_the_liquidation_imbalance_of_the_instant() {
    let record = measured("direction.mode = measure").unwrap();
    let picture = record.picture();
    // The fixture: spot above the perpetual and more buy liquidations.
    assert!(picture.basis_bps.unwrap() > 0.0);
    let imbalance = picture.liquidation_imbalance.unwrap();
    assert!(imbalance > 0.0 && imbalance <= 1.0);
    // No thesis yet: the move has no side and its state is neutral.
    assert_eq!(record.move_state().label(), MoveLabel::Neutral);
    assert_eq!(record.move_state().direction(), None);
}

#[test]
fn a_reverting_move_refuses_the_side_only_when_the_veto_is_on() {
    use crate::NoCall;
    use crate::input_spec::settings;
    use v2_entry_signals::{MoveReading, move_state};
    let reverting = MoveReading {
        thesis: Some(0.5),
        shock: Some(-0.9),
        withdrawal: Some(-0.6),
        flow: Some(-0.5),
        ..MoveReading::default()
    };
    let continuing = MoveReading {
        flow: Some(0.5),
        ..reverting
    };
    let long = Call::Side {
        direction: Direction::Up,
        strength: 0.4,
    };
    let (off, on) = (settings(""), settings("move_state.veto = true"));
    let state = |reading, keys| move_state(reading, keys);
    assert_eq!(state(reverting, &off).label(), MoveLabel::Reverts);
    assert_eq!(
        crate::live::vetoed(long, &state(reverting, &off), &off),
        long
    );
    let refused = Call::NoTrade(NoCall::MoveReverts);
    assert_eq!(
        crate::live::vetoed(long, &state(reverting, &on), &on),
        refused
    );
    assert_eq!(refused.word(), "move_reverts");
    assert_eq!(
        crate::live::vetoed(long, &state(continuing, &on), &on),
        long
    );
    // It never turns a no-trade into anything else.
    let warming = Call::NoTrade(NoCall::WarmingUp(v2_entry_signals::HorizonRole::Thesis));
    let kept = crate::live::vetoed(warming, &state(reverting, &on), &on);
    assert_eq!(kept, warming);
}

#[test]
fn the_volume_of_the_thesis_window_is_read_against_the_level_of_the_day() {
    // The scenario trades a steady quantity: the window is a usual one.
    // Notional follows the price, so the two sides read near one, not
    // the same number.
    for records in [sustained(1.0), sustained(-1.0)] {
        let record = records.last().unwrap();
        let ratio = record.picture().volume_ratio.expect("a level");
        assert!((0.8..=1.25).contains(&ratio), "{ratio}");
        assert_eq!(record.log().live.volume_ratio, Some(ratio));
        assert!(matches!(record.call(), Call::Side { .. }));
    }
    // Without a rolling state there is no level and nothing is stated.
    let bare = measured("direction.mode = measure").unwrap();
    assert_eq!(bare.picture().volume_ratio, None);
}

#[test]
fn the_approach_to_the_zones_and_what_the_day_did_at_them_are_recorded() {
    // The scenario drifts steadily: 30 bps over each risk window.
    let (up, down) = (
        sustained(1.0).last().unwrap(),
        sustained(-1.0).last().unwrap(),
    );
    let approach = up.picture().approach_bps.expect("two risk windows of mids");
    assert!((approach - 30.0).abs() < 0.5, "{approach}");
    assert!(up.picture().approach_change_bps.unwrap().abs() < 0.5);
    let mirrored = down.picture().approach_bps.unwrap();
    assert!((approach + mirrored).abs() < 1e-6, "{approach} {mirrored}");
    assert_eq!(up.log().live.approach_bps, Some(approach));
    // The plain zone rows carry the statistics of the zone they show.
    let zones = up.zones().expect("a zone map");
    for (zone, row) in [
        (zones.ceiling(), up.zone_rows().0),
        (zones.floor(), up.zone_rows().1),
    ] {
        let (Some(zone), Some(row)) = (zone, row) else {
            assert_eq!(zone.is_some(), row.is_some());
            continue;
        };
        let stats = zone.stats();
        assert_eq!((row.held, row.broken), (stats.held, stats.broken));
        assert_eq!(row.depth_ratio, stats.depth_ratio);
    }
    assert!(zones.ceiling().is_some() || zones.floor().is_some());
}
