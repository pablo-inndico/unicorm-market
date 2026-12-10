#![cfg(test)]
use crate::{InjectedFault, Store, VolatilityBarriers};
use v2_risk_contracts::TradeSide;
use v2_risk_simulation::{Fault, OpenState};

const T0: u64 = 20_796 * 86_400_000_000;
const S: u64 = 1_000_000;

fn window(seconds: u64, price: impl Fn(u64) -> f64) -> VolatilityBarriers {
    let mut barriers = VolatilityBarriers::default();
    for second in 0..=seconds {
        barriers.push(T0 + second * S, price(second));
    }
    barriers
}

#[test]
fn barriers_scale_with_realized_volatility_over_the_horizon() {
    // +/- 1 bp every second for a full horizon: sigma = sqrt(600) bp.
    let zigzag = window(600, |s| if s % 2 == 0 { 50_000.0 } else { 50_005.0 });
    let b = zigzag.barriers(T0 + 600 * S, 7.0).unwrap();
    assert!(
        (b.sigma_bps - 600f64.sqrt()).abs() < 0.01,
        "{}",
        b.sigma_bps
    );
    assert!((b.stop_bps - b.sigma_bps).abs() < 1e-9);
    assert!((b.target_bps - 1.5 * b.sigma_bps).abs() < 1e-9);
}

#[test]
fn quiet_market_keeps_the_floors_and_wild_market_the_caps() {
    let quiet = window(600, |_| 50_000.0)
        .barriers(T0 + 600 * S, 7.0)
        .unwrap();
    assert_eq!(
        (quiet.sigma_bps, quiet.stop_bps, quiet.target_bps),
        (0.0, 8.0, 21.0)
    );
    let wild = window(600, |s| if s % 2 == 0 { 50_000.0 } else { 50_100.0 });
    let b = wild.barriers(T0 + 600 * S, 7.0).unwrap();
    assert_eq!((b.stop_bps, b.target_bps), (80.0, 200.0));
}

#[test]
fn barriers_are_missing_until_the_window_is_long_and_fresh() {
    let short = window(500, |_| 50_000.0);
    assert_eq!(
        short.barriers(T0 + 500 * S, 7.0),
        None,
        "under 540 s of history"
    );
    let full = window(600, |_| 50_000.0);
    assert!(full.barriers(T0 + 605 * S, 7.0).is_some());
    assert_eq!(
        full.barriers(T0 + 606 * S, 7.0),
        None,
        "the feed went quiet"
    );
    let mut sparse = VolatilityBarriers::default();
    for second in (0..=600).step_by(2) {
        sparse.push(T0 + second * S, 50_000.0);
    }
    assert_eq!(sparse.barriers(T0 + 600 * S, 7.0), None, "too few samples");
    let mut dense = window(600, |_| 50_000.0);
    dense.push(T0 + 600 * S + 1, f64::NAN);
    dense.push(T0 + 600 * S + 2, 51_000.0);
    assert_eq!(
        dense.barriers(T0 + 600 * S, 7.0).unwrap().sigma_bps,
        0.0,
        "one sample per second"
    );
}

#[test]
fn old_samples_leave_the_window() {
    let mut barriers = window(600, |s| if s % 2 == 0 { 50_000.0 } else { 50_100.0 });
    for second in 601..=1_300 {
        barriers.push(T0 + second * S, 50_000.0);
    }
    assert_eq!(
        barriers.barriers(T0 + 1_300 * S, 7.0).unwrap().sigma_bps,
        0.0
    );
}

#[test]
fn fault_cycle_leaves_half_the_trades_clean_and_is_off_by_default() {
    let cycle: Vec<_> = (0..6).map(|i| InjectedFault::for_trade(i, true)).collect();
    use InjectedFault::{ConnectionLoss, None as Clean, RejectStop, SilentVenue};
    assert_eq!(
        cycle,
        [Clean, Clean, RejectStop, Clean, SilentVenue, ConnectionLoss]
    );
    assert_eq!(InjectedFault::for_trade(8, true), RejectStop);
    assert!((0..12).all(|i| InjectedFault::for_trade(i, false) == Clean));
    assert_eq!(
        (RejectStop.venue(), SilentVenue.venue()),
        (Fault::Reject, Fault::Silence)
    );
    assert_eq!(
        (ConnectionLoss.venue(), Clean.venue()),
        (Fault::None, Fault::None)
    );
}

#[test]
fn connection_loss_hides_the_market_for_one_minute_only() {
    let loss = InjectedFault::ConnectionLoss;
    assert!(!loss.hides_market(19_999_999));
    assert!(loss.hides_market(20 * S) && loss.hides_market(79_999_999));
    assert!(!loss.hides_market(80 * S));
    assert!(!InjectedFault::RejectStop.hides_market(30 * S));
    for fault in [
        InjectedFault::None,
        InjectedFault::RejectStop,
        InjectedFault::SilentVenue,
        loss,
    ] {
        assert_eq!(InjectedFault::parse(fault.name()), fault);
    }
    assert_eq!(InjectedFault::parse("garbage"), InjectedFault::None);
}

fn state() -> OpenState {
    OpenState {
        side: TradeSide::Short,
        quantity: 0.057,
        midpoint: 50_123.45,
        spread_bps: 0.02,
        target_distance_bps: 36.5,
        stop_distance_bps: 24.25,
        opened_at_us: T0,
        last_seen_us: T0 + 5 * S,
        buy_impact_quote: 0.011,
        sell_impact_quote: f64::NAN,
        protection_confirmed: true,
        counterfactual: true,
        fault: Fault::Silence,
        entry_half_spread_quote: 0.0029,
        entry_impact_quote: 0.011,
        max_favorable_bps: 3.5,
        max_adverse_bps: -7.25,
        held_blind_us: 4 * S,
        unprotected_us: 150_000,
    }
}

#[test]
fn open_position_survives_a_restart_and_is_cleared_at_close() {
    let mut store = Store::in_memory().unwrap();
    store.start_run(T0, "BTCUSDT", "spec").unwrap();
    assert_eq!(store.load_open().unwrap(), None);
    store
        .save_open(&state(), InjectedFault::SilentVenue)
        .unwrap();
    let mut later = state();
    later.last_seen_us = T0 + 10 * S;
    later.max_adverse_bps = -9.0;
    store.save_open(&later, InjectedFault::SilentVenue).unwrap();
    let (loaded, fault) = store.load_open().unwrap().unwrap();
    assert_eq!(fault, InjectedFault::SilentVenue);
    assert!(
        loaded.sell_impact_quote.is_nan(),
        "an unknown impact stays unknown"
    );
    let mut comparable = loaded;
    comparable.sell_impact_quote = 0.0;
    later.sell_impact_quote = 0.0;
    assert_eq!(comparable, later, "one row, last write wins");
    store.clear_open().unwrap();
    assert_eq!(store.load_open().unwrap(), None);
}
