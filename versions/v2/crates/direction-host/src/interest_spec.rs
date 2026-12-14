use v2_runtime_core::MarketEvent;

use crate::RollingState;
use crate::fixtures::{SECOND, T0, open_interest, settings};
use crate::state::Applied;

/// A sample stamped `after_us` past `T0`.
fn sample(after_us: u64, base: f64) -> v2_runtime_core::OpenInterestSample {
    match open_interest(after_us, 1, base) {
        MarketEvent::OpenInterest(sample) => sample,
        _ => unreachable!(),
    }
}

#[test]
fn a_polled_open_interest_behind_the_stream_clock_still_sets_the_level() {
    let mut state = RollingState::new(&settings(""));
    // The streams already moved the clock ten seconds on.
    state.grid.roll(T0 + 10 * SECOND);
    let lagging = sample(7 * SECOND, 100_000.0);
    assert_eq!(state.note_open_interest(&lagging), Applied::Taken);
    let level = state.grid.now(T0 + 10 * SECOND).open_interest_base;
    assert_eq!(level, Some(100_000.0));
}

#[test]
fn only_a_newer_sample_replaces_the_level() {
    let mut state = RollingState::new(&settings(""));
    state.grid.roll(T0 + 10 * SECOND);
    let first = sample(5 * SECOND, 100_000.0);
    assert_eq!(state.note_open_interest(&first), Applied::Taken);
    let older = sample(4 * SECOND, 90_000.0);
    assert_eq!(state.note_open_interest(&older), Applied::Duplicate);
    assert_eq!(state.note_open_interest(&first), Applied::Duplicate);
    let newer = sample(9 * SECOND, 100_500.0);
    assert_eq!(state.note_open_interest(&newer), Applied::Taken);
    let level = state.grid.now(T0 + 10 * SECOND).open_interest_base;
    assert_eq!(level, Some(100_500.0));
}
