//! The volume filter reads the day's own level, refuses a side on too
//! little volume and never names or changes one.
use v2_entry_signals::Direction;

use super::{VolumeLevel, quiet};
use crate::input_spec::settings;
use crate::{Call, NoCall};

const MINUTE: u64 = 60_000_000;
const THESIS: u64 = 600_000_000;
const START: u64 = 1_796_774_400_000_000;

/// A level after `minutes` of `per_minute` quote traded each minute.
fn steady(minutes: u64, per_minute: f64) -> (VolumeLevel, u64, f64) {
    let mut level = VolumeLevel::new(&settings(""));
    for minute in 0..=minutes {
        level.mark(START + minute * MINUTE, minute as f64 * per_minute);
    }
    (level, START + minutes * MINUTE, minutes as f64 * per_minute)
}

#[test]
fn a_usual_window_reads_one_and_a_quiet_one_reads_its_share() {
    let (level, now, total) = steady(120, 1_000.0);
    let usual = level.ratio(now, total, 10_000.0, THESIS).unwrap();
    assert!((usual - 1.0).abs() < 1e-9, "{usual}");
    let quiet = level.ratio(now, total, 2_500.0, THESIS).unwrap();
    assert!((quiet - 0.25).abs() < 1e-9, "{quiet}");
}

#[test]
fn no_ratio_is_stated_before_the_level_has_its_history_or_without_volume() {
    let (young, now, total) = steady(19, 1_000.0);
    assert_eq!(young.ratio(now, total, 10_000.0, THESIS), None);
    let (silent, now, total) = steady(120, 0.0);
    assert_eq!(silent.ratio(now, total, 0.0, THESIS), None);
}

#[test]
fn the_level_is_the_days_own_and_its_memory_is_bounded() {
    // A burst three days ago, then three days of a steady market.
    let mut level = VolumeLevel::new(&settings(""));
    level.mark(START, 0.0);
    level.mark(START + MINUTE, 1e12);
    let minutes = 3 * 24 * 60;
    for minute in 2..=minutes {
        level.mark(START + minute * MINUTE, 1e12 + minute as f64 * 1_000.0);
    }
    assert!(level.marks() <= 24 * 60 + 1, "{}", level.marks());
    let (now, total) = (START + minutes * MINUTE, 1e12 + minutes as f64 * 1_000.0);
    let ratio = level.ratio(now, total, 10_000.0, THESIS).unwrap();
    assert!((ratio - 1.0).abs() < 1e-6, "{ratio}");
    // Marks closer than a minute are not kept.
    let before = level.marks();
    level.mark(now + 1, total);
    assert_eq!(level.marks(), before);
}

#[test]
fn too_little_volume_refuses_either_side_alike_and_never_names_one() {
    let keys = settings("");
    let side = |direction| Call::Side {
        direction,
        strength: 0.4,
    };
    let refused = Call::NoTrade(NoCall::VolumeTooLow);
    for direction in [Direction::Up, Direction::Down] {
        assert_eq!(quiet(side(direction), Some(0.49), &keys), refused);
        assert_eq!(quiet(side(direction), Some(0.5), &keys), side(direction));
        // An unknown level refuses nothing.
        assert_eq!(quiet(side(direction), None, &keys), side(direction));
    }
    assert_eq!(refused.word(), "volume_too_low");
    let warming = Call::NoTrade(NoCall::WarmingUp(v2_entry_signals::HorizonRole::Thesis));
    assert_eq!(quiet(warming, Some(0.0), &keys), warming);
    let off = settings("volume.min_ratio = 0");
    assert_eq!(
        quiet(side(Direction::Up), Some(0.0), &off),
        side(Direction::Up)
    );
}
