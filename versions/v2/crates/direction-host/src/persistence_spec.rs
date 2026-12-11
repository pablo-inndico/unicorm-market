//! A move speaks for a slow window only when it is spread over it.
use crate::fixtures::{Phase, SECOND, T0, flat, phased, settings};
use crate::persistence::spread_over;
use crate::{RollingState, grid::Grid};

const MINUTE_US: u64 = 60 * SECOND;

fn rising(seconds: u64) -> Phase {
    Phase {
        seconds,
        drift: 0.000_05,
        queues: (9.0, 1.0),
        trades: (1.0, 0.3),
    }
}

/// The grid after `phases`, and the exchange time just after them.
fn grid_after(phases: &[Phase]) -> (Grid, u64) {
    let keys = settings("");
    let mut state = RollingState::new(&keys);
    let seconds: u64 = phases.iter().map(|phase| phase.seconds).sum();
    for (event, market) in phased(1.0, phases) {
        state.apply(&event, &market);
    }
    (state.grid().clone(), T0 + seconds * SECOND - 200_000)
}

#[test]
fn a_move_is_spread_when_most_parts_of_the_window_carry_their_share_of_it() {
    let ladder = settings("").direction.ladder;
    // Twenty minutes of a steady rise: every quarter carries a quarter.
    let (steady, now) = grid_after(&[rising(21 * 60)]);
    assert!(spread_over(&steady, now, 20 * MINUTE_US, &ladder));
    // Seventeen flat minutes and three rising: one quarter carries it all.
    let (late, now) = grid_after(&[flat(18 * 60), rising(3 * 60)]);
    assert!(!spread_over(&late, now, 20 * MINUTE_US, &ladder));
    // The same three minutes are spread over a three-minute window.
    assert!(spread_over(&late, now, 3 * MINUTE_US, &ladder));
    // A rise that stopped five minutes ago still filled three quarters.
    let (stopped, now) = grid_after(&[rising(16 * 60), flat(5 * 60)]);
    assert!(spread_over(&stopped, now, 20 * MINUTE_US, &ladder));
    // A window the grid does not cover confirms nothing, nor a flat one.
    assert!(!spread_over(&steady, now, 40 * MINUTE_US, &ladder));
    let (quiet, now) = grid_after(&[flat(21 * 60)]);
    assert!(!spread_over(&quiet, now, 20 * MINUTE_US, &ladder));
}
