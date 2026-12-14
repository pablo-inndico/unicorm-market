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

#[test]
fn the_grid_never_holds_more_than_its_capacity_and_refuses_a_time_before_the_open_step() {
    let mut grid = Grid::new(STEP, 4);
    for second in 0..50 {
        assert_eq!(grid.roll(T0 + second * STEP), Clock::Taken);
        grid.add_trade(true, 100.0, 1.0);
    }
    assert_eq!(grid.len(), 4);
    assert_eq!(
        grid.at(T0 + 45 * STEP),
        None,
        "the oldest samples were dropped"
    );
    assert_eq!(grid.at(T0 + 46 * STEP).unwrap().flow.buy_base, 46.0);

    let before = grid.clone();
    assert_eq!(grid.roll(T0 + 48 * STEP + 999_999), Clock::Late);
    assert_eq!(grid, before, "a late time changes nothing");
    // Inside the open step any order is taken.
    assert_eq!(grid.roll(T0 + 49 * STEP + 5), Clock::Taken);
    assert_eq!(grid.roll(T0 + 49 * STEP + 1), Clock::Taken);
}

fn filled(seconds: u64) -> Grid {
    let mut grid = Grid::new(STEP, 600);
    for second in 0..=seconds {
        grid.roll(T0 + second * STEP);
        grid.set_book(Some(book(100.0 + second as f64)));
        grid.add_trade(true, 100.0, 1.0);
    }
    grid
}

#[test]
fn a_window_is_read_as_evenly_spaced_samples_and_is_absent_until_it_is_covered() {
    let grid = filled(60);
    let now = T0 + 60 * STEP + 10;
    // Thirty seconds in three parts: four closed samples, ten seconds
    // apart, ending at the newest boundary so that every part is equal.
    let series = grid.series(now, 30 * STEP, 3).unwrap();
    let times: Vec<u64> = series.iter().map(|sample| sample.at_us - T0).collect();
    assert_eq!(times, [30 * STEP, 40 * STEP, 50 * STEP, 60 * STEP]);
    let bought: Vec<f64> = series.iter().map(|sample| sample.flow.buy_base).collect();
    assert_eq!(bought, [30.0, 40.0, 50.0, 60.0]);

    assert_eq!(
        grid.series(now, 60 * STEP, 3),
        None,
        "the start is not covered yet"
    );
    assert_eq!(grid.series(now, 30 * STEP, 0), None);
    let (before, after) = grid.span(now, 20 * STEP).unwrap();
    assert_eq!(
        (before.at_us - T0, after.at_us - T0),
        (40 * STEP, 60 * STEP)
    );
    assert_eq!(grid.span(now, 61 * STEP), None);
}

#[test]
fn the_mids_of_a_window_are_one_per_step_and_need_their_coverage() {
    let grid = filled(60);
    let now = T0 + 60 * STEP + 10;
    let mids = grid.mids(now, 30 * STEP, 0.9).unwrap();
    assert_eq!(mids.len(), 30);
    assert_eq!((mids[0], mids[29]), (130.0, 159.0));
    assert_eq!(grid.mids(now, 61 * STEP, 0.9), None, "not covered yet");
    // A book missing for a third of the steps is too little coverage.
    let mut gappy = Grid::new(STEP, 600);
    for second in 0..=60 {
        gappy.roll(T0 + second * STEP);
        let seen = second % 3 != 0;
        gappy.set_book(seen.then(|| book(100.0)));
    }
    assert_eq!(gappy.mids(now, 30 * STEP, 0.9), None);
    assert_eq!(gappy.mids(now, 30 * STEP, 0.6).map(|m| m.len()), Some(30));
}

#[test]
fn a_step_without_a_book_or_a_sample_holds_the_mid_before_it() {
    // One step without a book and one step the grid never rolled through:
    // the window still has one mid per step, so a position is a time.
    let mut grid = Grid::new(STEP, 600);
    for second in 0..=60 {
        if second == 40 {
            continue;
        }
        grid.roll(T0 + second * STEP);
        let seen = second != 50;
        grid.set_book(seen.then(|| book(100.0 + second as f64)));
    }
    let now = T0 + 60 * STEP + 10;
    let mids = grid.mids(now, 30 * STEP, 0.9).unwrap();
    assert_eq!(mids.len(), 30);
    assert_eq!(mids[29], 159.0);
    // A sample at a boundary carries the book of the step before it.
    assert_eq!(mids[9], mids[8], "the step never rolled through");
    assert_eq!(mids[20], mids[19], "the step without a book");
}
