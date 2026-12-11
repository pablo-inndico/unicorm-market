//! The readings of the slow rungs and of single events.
use v2_entry_signals::pieces::{Frozen, Measured};

use crate::RollingState;
use crate::fixtures::{SECOND, T0, book, settings};
use crate::readings::Readings;
use crate::readings_spec::value;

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
    let (ours, theirs) = (settings(""), settings("direction.grid_step_us = 2000000"));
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
