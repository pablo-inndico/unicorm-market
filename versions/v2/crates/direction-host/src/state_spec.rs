//! The rolling state changes only through accepted events on the
//! exchange clock.
use crate::fixtures::{SECOND, T0, book, depth, settings, trade};
use crate::{Applied, Refused, RollingState};

const BID: [(f64, f64); 2] = [(99.98, 2.0), (99.97, 3.0)];
const ASK: [(f64, f64); 2] = [(100.02, 1.0), (100.03, 3.0)];

#[test]
fn accepted_book_and_trade_events_reach_the_grid_on_the_exchange_clock() {
    let mut state = RollingState::new(&settings(""));
    let market = book(100_000, 1, &BID, &ASK);
    assert_eq!(state.apply(&depth(100_000, 1), &market), Applied::Taken);
    assert_eq!(
        state.apply(&trade(200_000, 1, true, 100.02, 0.5), &market),
        Applied::Taken
    );
    assert_eq!(
        state.apply(&trade(300_000, 2, false, 99.98, 0.25), &market),
        Applied::Taken
    );

    let live = state.grid().now(T0 + 300_000);
    let levels = live.book.unwrap();
    assert_eq!(levels.mid, 100.0);
    assert!((levels.spread_bps - 4.0).abs() < 1e-9);
    assert_eq!((levels.bid_depth_base, levels.ask_depth_base), (5.0, 4.0));
    assert_eq!((live.flow.buy_base, live.flow.sell_base), (0.5, 0.25));
    assert!((live.flow.buy_quote - 50.01).abs() < 1e-9);

    // The first event of the next second closes the sample of its boundary.
    state.apply(&depth(SECOND + 1, 2), &book(SECOND + 1, 2, &BID, &ASK));
    assert_eq!(state.grid().at(T0 + SECOND).unwrap().flow.buy_base, 0.5);
    assert_eq!(state.refused(), Refused::default());
}

#[test]
fn a_duplicate_or_late_event_is_counted_and_changes_nothing() {
    let mut state = RollingState::new(&settings(""));
    let market = book(100_000, 5, &BID, &ASK);
    state.apply(&depth(100_000, 5), &market);
    state.apply(&trade(200_000, 7, true, 100.02, 0.5), &market);
    state.apply(&depth(2 * SECOND, 6), &book(2 * SECOND, 6, &BID, &ASK));
    let before = state.grid().clone();

    // The same trade again, an older trade, and the same book again.
    assert_eq!(
        state.apply(&trade(2 * SECOND, 7, true, 100.02, 0.5), &market),
        Applied::Duplicate
    );
    assert_eq!(
        state.apply(&trade(2 * SECOND, 3, false, 99.98, 9.0), &market),
        Applied::Duplicate
    );
    let same_book = book(2 * SECOND + 10, 6, &[(90.0, 1.0)], &[(91.0, 1.0)]);
    assert_eq!(
        state.apply(&depth(2 * SECOND + 10, 6), &same_book),
        Applied::Duplicate
    );
    // A new trade stamped before the open second.
    assert_eq!(
        state.apply(&trade(SECOND + 999_999, 8, false, 99.98, 9.0), &market),
        Applied::Late
    );

    assert_eq!(state.grid(), &before);
    assert_eq!(
        state.refused(),
        Refused {
            late: 1,
            duplicate: 3
        }
    );
    // The late trade's sequence was not consumed: the stream goes on.
    assert_eq!(
        state.apply(&trade(2 * SECOND + 20, 9, true, 100.02, 1.0), &market),
        Applied::Taken
    );
}
