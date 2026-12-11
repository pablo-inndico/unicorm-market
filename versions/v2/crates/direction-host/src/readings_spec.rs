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
    assert_eq!(
        value(&empty.sweep),
        Some(None),
        "no trade is no sweep, not a warm-up"
    );
    let rest = Readings {
        sweep: Readings::warming(T0).sweep,
        ..empty
    };
    assert_eq!(rest, Readings::warming(T0));
}

/// Seventy seconds: buyers lift one unit per second for sixty seconds,
/// then sellers hit two per second, the mid climbs one cent per second
/// and the ask side thins while the spread widens at the end.
pub(crate) fn seventy_seconds(state: &mut RollingState) -> u64 {
    let mut now = 0;
    for second in 0..=70_u64 {
        now = second * SECOND;
        let mid = 100.0 + second as f64 * 0.01;
        let wide = if second >= 68 { 0.03 } else { 0.01 };
        let bid = [(mid - wide, 6.0), (mid - wide - 0.01, 4.0)];
        let ask = [
            (mid + wide, 2.0),
            (mid + wide + 0.01, 8.0 - second as f64 * 0.1),
        ];
        let market = book(now, second + 1, &bid, &ask);
        state.apply(&depth(now, second + 1), &market);
        let buyer = second < 60;
        let size = if buyer { 1.0 } else { 2.0 };
        state.apply(&trade(now + 500_000, second + 1, buyer, mid, size), &market);
    }
    T0 + now + 600_000
}

#[test]
fn the_flow_and_depth_windows_are_differences_of_two_grid_samples() {
    let keys = settings("");
    let mut state = RollingState::new(&keys);
    let now = seventy_seconds(&mut state);
    let readings = Readings::freeze(&state, now, &keys);

    // Risk window, 30 s: from the 40 s boundary to the 70 s boundary, the
    // states of seconds 39 and 69.
    let flow = value(&readings.flow_move).unwrap();
    assert_eq!((flow.buy_base, flow.sell_base), (20.0, 20.0));
    assert!((flow.mid_before - 100.39).abs() < 1e-9 && (flow.mid_after - 100.69).abs() < 1e-9);
    let sensitivity = value(&readings.sensitivity).unwrap();
    assert_eq!(sensitivity.flow, flow);
    let risk = value(&readings.depth_risk).unwrap();
    assert_eq!((risk.bid_before_base, risk.bid_after_base), (10.0, 10.0));
    assert!((risk.ask_before_base - 6.1).abs() < 1e-9 && (risk.ask_after_base - 3.1).abs() < 1e-9);

    // Timing windows: 5 s for absorption, 1 s for the depth step.
    let absorption = value(&readings.absorption).unwrap();
    assert_eq!((absorption.buy_base, absorption.sell_base), (0.0, 10.0));
    let step = value(&readings.depth_step).unwrap();
    assert!((step.ask_before_base - step.ask_after_base - 0.1).abs() < 1e-9);

    // Shock over the last 5 s against the 5 s before: sellers both times.
    let shock = value(&readings.shock).unwrap();
    assert!((shock.price_change_bps - 0.05 / 100.64 * 10_000.0).abs() < 1e-6);
    assert!((shock.spread_excess_bps - (0.06 / 100.69 - 0.02 / 100.64) * 10_000.0).abs() < 1e-6);
    assert_eq!((shock.direction_signal, shock.pressure_flip), (-1.0, false));

    // Before a window is covered its readings warm up.
    let early = Readings::freeze(&state, T0 + 20 * SECOND, &keys);
    assert_eq!(
        early.flow_move,
        Readings::warming(T0 + 20 * SECOND).flow_move
    );
}

#[test]
fn minute_bars_and_the_short_windows_feed_the_pieces_at_their_own_horizon() {
    let keys = settings("");
    let (state, now) = crate::fixtures::trended(&keys, 1.0, 4 * 60);
    let readings = Readings::freeze(&state, now, &keys);

    let context = value(&readings.context).unwrap();
    assert!(
        context.vwap_deviation_bps.is_some_and(|bps| bps > 0.0),
        "{context:?}"
    );
    assert_eq!(context.trend_1h, None, "an hour of bars is not covered yet");
    // cvd: its three one-minute buckets, buyers ahead in each.
    let deltas = value(&readings.deltas).unwrap();
    assert_eq!(deltas.len(), keys.pieces.cvd.minutes);
    assert!(
        deltas
            .iter()
            .all(|minute| minute.buy_quote > 3.0 * minute.sell_quote)
    );
    // flow persistence: its eight one-step samples.
    let flow = value(&readings.flow).unwrap();
    assert_eq!(flow.len(), keys.pieces.flow_persistence.window);
    let near = |amount: f64, expected: f64| (amount - expected).abs() < 1e-9;
    assert!(
        flow.iter()
            .all(|sample| near(sample.buy_base, 1.0) && near(sample.sell_base, 0.3))
    );
    // hurst: the closes of the completed minutes, oldest first.
    let closes = value(&readings.closes).unwrap();
    assert_eq!(closes.len(), 3);
    assert!(closes.windows(2).all(|pair| pair[1] > pair[0]));
}

#[test]
fn each_slow_rung_reads_its_own_window_and_warms_up_until_it_is_covered() {
    let keys = settings("");
    let (state, now) = crate::fixtures::trended(&keys, 1.0, 11 * 60);
    let readings = Readings::freeze(&state, now, &keys);
    let [thesis, context_short, ..] = &readings.rungs;

    // Thesis, ten minutes: covered after eleven.
    let trend = value(&thesis.trend)
        .unwrap()
        .trend_1h
        .expect("ten minutes of closes");
    assert!(
        trend.z > 0.0 && (trend.change_bps - 120.0).abs() < 15.0,
        "{trend:?}"
    );
    let deltas = value(&thesis.deltas).unwrap();
    assert_eq!(deltas.len(), keys.pieces.cvd.minutes);
    let bought: f64 = deltas.iter().map(|part| part.buy_quote).sum();
    assert!(
        (bought / 100.0 - 600.0).abs() < 10.0,
        "ten minutes of one unit a second: {bought}"
    );
    let closes = value(&thesis.closes).unwrap();
    assert_eq!(closes.len(), keys.pieces.hurst.bars);
    assert!(closes.last() > closes.first());
    let flow = value(&thesis.flow).unwrap();
    assert_eq!(flow.len(), keys.pieces.flow_persistence.window);
    assert!(
        (flow[0].buy_base - 75.0).abs() < 1e-6,
        "an eighth of ten minutes: {flow:?}"
    );

    // Context, twenty minutes: not covered yet, so it warms up.
    let warming = Readings::warming(now);
    assert_eq!(context_short.deltas, warming.rungs[1].deltas);
    assert_eq!(context_short.closes, warming.rungs[1].closes);
    assert_eq!(context_short.flow, warming.rungs[1].flow);
    assert_eq!(context_short.trend, warming.rungs[1].trend);
}

#[test]
fn open_interest_liquidations_and_aggressor_times_are_remembered_per_event() {
    use crate::fixtures::{liquidation, open_interest};
    let keys = settings("");
    let (mut state, _) = crate::fixtures::trended(&keys, 1.0, 11 * 60);
    let last = 11 * 60 * SECOND;
    let market = book(last, 9_000, &[(100.0, 1.0)], &[(100.1, 1.0)]);
    assert_eq!(
        value(&Readings::freeze(&state, T0 + last, &keys).liquidation),
        None
    );
    state.apply(&liquidation(last + 10, 1, true, 100.1, 0.75), &market);
    let now = T0 + last + 20;
    let readings = Readings::freeze(&state, now, &keys);

    // The newest liquidation order, frozen at its own exchange time.
    let order = value(&readings.liquidation).unwrap();
    assert_eq!(
        (order.side, order.quantity_base),
        (v2_entry_signals::Direction::Up, 0.75)
    );
    assert_eq!(
        readings.liquidation,
        Frozen::new(Measured::Ready(order), T0 + last + 10)
    );
    // The two newest open-interest observations, five seconds apart.
    let step = value(&readings.oi).unwrap();
    assert!(
        (step.oi_after - step.oi_before - 5.0).abs() < 1e-6,
        "{step:?}"
    );
    assert!(step.price_after > step.price_before);
    // Open interest over the ten minutes of the thesis rung.
    let thesis = value(&readings.rungs[0].oi).unwrap();
    assert!(
        (thesis.oi_after / thesis.oi_before - 1.012).abs() < 1e-3,
        "{thesis:?}"
    );
    assert!((thesis.price_after / thesis.price_before - 1.012).abs() < 1e-3);
    assert_eq!(readings.rungs[1].oi, Readings::warming(now).rungs[1].oi);
    // Every aggressor time of the state's life, inside the context window.
    let hawkes = value(&readings.hawkes).unwrap();
    assert_eq!(
        (hawkes.buy.times_us.len(), hawkes.sell.times_us.len()),
        (660, 660)
    );
    assert_eq!(
        (hawkes.buy.start_us, hawkes.buy.end_us),
        (T0 + 300_000, now)
    );

    // The same liquidation or an older open interest again changes nothing.
    assert_eq!(
        state.apply(&liquidation(last + 10, 1, true, 100.1, 0.75), &market),
        crate::Applied::Duplicate
    );
    assert_eq!(
        state.apply(&open_interest(last - 9 * SECOND, 5, 1.0), &market),
        crate::Applied::Duplicate
    );
}

#[test]
fn each_kalman_filter_observes_at_the_cadence_of_its_own_horizon() {
    let keys = settings("");
    let (state, now) = crate::fixtures::trended(&keys, 1.0, 11 * 60);
    let readings = Readings::freeze(&state, now, &keys);
    let observations = |frozen| {
        value(frozen).map(|filter: v2_entry_signals::pieces::KalmanTrend| filter.observations())
    };
    // One observation per one-second step for the timing piece.
    assert_eq!(observations(&readings.kalman), Some(659));
    // Thirty observations make a rung usable: one every 20 s on the ten
    // minute thesis, one every 40 s on the twenty minute context.
    assert_eq!(observations(&readings.rungs[0].kalman), Some(32));
    assert_eq!(observations(&readings.rungs[1].kalman), Some(16));
    assert_eq!(observations(&readings.rungs[3].kalman), Some(4));
    let thesis = value(&readings.rungs[0].kalman).unwrap();
    assert!(thesis.filtered_price() > 100.0 && thesis.filtered_pressure() > 0.0);
    let empty = Readings::freeze(&RollingState::new(&keys), T0, &keys);
    assert_eq!(empty.kalman, Readings::warming(T0).kalman);
}

#[test]
fn a_state_built_under_other_settings_is_never_read_as_ours() {
    let (ours, theirs) = (settings(""), settings("direction.grid_step_us = 500000"));
    let (state, now) = crate::fixtures::trended(&theirs, 1.0, 120);
    let readings = Readings::freeze(&state, now, &ours);
    let invalid = |frozen: &Frozen<f64>| *frozen == Frozen::new(Measured::Invalid, now);
    assert!(invalid(&readings.depth_imbalance));
    assert_eq!(readings.flow_move, Frozen::new(Measured::Invalid, now));
    assert_eq!(
        readings.rungs[0].deltas,
        Frozen::new(Measured::Invalid, now)
    );
    assert_eq!(readings.sweep, Frozen::new(Measured::Invalid, now));
}
