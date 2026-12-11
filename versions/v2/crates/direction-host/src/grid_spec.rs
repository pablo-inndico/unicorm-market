//! The sample grid closes the state at fixed steps of the exchange clock.
use crate::grid::{BookLevels, Clock, Grid, Sample};

pub(crate) const T0: u64 = 1_796_774_400_000_000;
const STEP: u64 = 1_000_000;

pub(crate) fn book(mid: f64) -> BookLevels {
    BookLevels {
        mid,
        spread_bps: 1.0,
        bid_depth_base: 5.0,
        ask_depth_base: 4.0,
    }
}

#[test]
fn a_sample_is_closed_at_each_step_boundary_with_the_state_before_it() {
    let mut grid = Grid::new(STEP, 8);
    assert_eq!(grid.roll(T0 + 100_000), Clock::Taken);
    grid.set_book(Some(book(100.0)));
    grid.add_trade(true, 100.0, 2.0);
    assert_eq!(grid.len(), 0, "nothing closes inside the first step");

    assert_eq!(grid.roll(T0 + STEP + 300_000), Clock::Taken);
    grid.add_trade(false, 101.0, 1.0);
    grid.set_open_interest(900.0);
    assert_eq!(grid.len(), 1);
    let first: Sample = grid.at(T0 + STEP + 999_999).unwrap();
    assert_eq!(first.at_us, T0 + STEP);
    assert_eq!(first.book, Some(book(100.0)));
    assert_eq!((first.flow.buy_base, first.flow.buy_quote), (2.0, 200.0));
    assert_eq!(
        (first.flow.sell_base, first.open_interest_base),
        (0.0, None)
    );
    assert_eq!(
        grid.at(T0 + STEP - 1),
        None,
        "no sample before the first boundary"
    );

    // A jump over several steps closes one sample, at the newest boundary.
    assert_eq!(grid.roll(T0 + 5 * STEP + 1), Clock::Taken);
    assert_eq!(grid.len(), 2);
    let second = grid.at(T0 + 9 * STEP).unwrap();
    assert_eq!(second.at_us, T0 + 5 * STEP);
    assert_eq!(
        (second.flow.sell_base, second.flow.sell_quote),
        (1.0, 101.0)
    );
    assert_eq!(second.open_interest_base, Some(900.0));
    assert_eq!(grid.at(T0 + 4 * STEP).unwrap().at_us, T0 + STEP);

    let live = grid.now(T0 + 5 * STEP + 7);
    assert_eq!((live.at_us, live.flow), (T0 + 5 * STEP + 7, second.flow));
}
