//! One frozen copy of the rolling state per decision.
use v2_entry_signals::pieces::{Frozen, Measured};

use crate::RollingState;
use crate::fixtures::{SECOND, T0, book, depth, settings, trade};
use crate::readings::Readings;

pub(crate) fn value<T: Clone>(frozen: &Frozen<T>) -> Option<T> {
    let mut seen = None;
    let _ = frozen.clone().then(|inner| {
        seen = Some(inner);
        Measured::<()>::Invalid
    });
    seen
}

/// A book around `mid` whose best bid holds `bid` and best ask `ask`.
pub(crate) fn top(mid: f64, bid: f64, ask: f64) -> ([(f64, f64); 2], [(f64, f64); 2]) {
    (
        [(mid - 0.01, bid), (mid - 0.02, 4.0)],
        [(mid + 0.01, ask), (mid + 0.02, 4.0)],
    )
}

#[test]
fn the_trackers_are_read_once_from_the_book_and_the_trades() {
    let keys = settings("");
    let mut state = RollingState::new(&keys);
    let mut now = 0;
    // A bid that keeps growing while the ask is eaten by aggressive buys.
    for tick in 0..640_u64 {
        now = tick * 250_000;
        let (bid, ask) = top(
            100.0,
            5.0 + tick as f64 * 0.05,
            (4.0 - tick as f64 * 0.005).max(0.5),
        );
        state.apply(&depth(now, tick + 1), &book(now, tick + 1, &bid, &ask));
        state.apply(
            &trade(
                now + 1,
                tick + 1,
                true,
                100.01 + (tick % 5) as f64 * 0.01,
                0.4,
            ),
            &book(now, tick + 1, &bid, &ask),
        );
    }
    // Four aggressive buys walking up three prices inside half a second.
    let (bid, ask) = top(100.0, 37.0, 0.8);
    for (step, price) in [100.06, 100.08, 100.10, 100.10].into_iter().enumerate() {
        let (at, sequence) = (now + 2 + step as u64 * 1_000, 1_000 + step as u64);
        state.apply(
            &trade(at, sequence, true, price, 1.0),
            &book(now, 640, &bid, &ask),
        );
    }
    let readings = Readings::freeze(&state, T0 + now + SECOND / 100, &keys);
    let depletion = value(&readings.depletion).expect("both best queues were seen");
    assert!(depletion.ask_depletion > depletion.bid_depletion);
    let imbalance = value(&readings.depth_imbalance).unwrap();
    assert!(imbalance > 0.3 && imbalance <= 1.0, "{imbalance}");
    assert!(value(&readings.ofi).is_some_and(|ofi| ofi.slow > 0.0));
    let sweep = value(&readings.sweep).unwrap();
    assert!(sweep.is_some_and(|sweep| sweep.direction == v2_entry_signals::Direction::Up));

    // With nothing seen, everything warms up; nothing is invented.
    let empty = Readings::freeze(&RollingState::new(&keys), T0, &keys);
    assert_eq!(value(&empty.sweep), Some(None), "no trade is no sweep, not a warm-up");
    let rest = Readings {
        sweep: Readings::warming(T0).sweep,
        ..empty
    };
    assert_eq!(rest, Readings::warming(T0));
}
