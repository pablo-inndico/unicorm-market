#![cfg(test)]
use crate::{ExitReason, Scenario, Session, TradeReport, catalogue, reference_terms, run_trade};
use v2_execution_economics::Reconciliation;
use v2_risk_contracts::{ActionReason, VerdictClass};

const START_US: u64 = 20_796 * 86_400_000_000 + 43_200_000_000;
const S: u64 = 1_000_000;

fn scenario(name: &str) -> Scenario {
    catalogue().into_iter().find(|s| s.name == name).unwrap()
}
fn run(name: &str) -> TradeReport {
    let mut session = Session::new(reference_terms(), START_US);
    run_trade(&mut session, &scenario(name)).unwrap()
}
fn close(actual: f64, expected: f64, tolerance: f64) {
    assert!(
        (actual - expected).abs() <= tolerance,
        "actual {actual} expected {expected}"
    );
}

#[test]
fn target_trade_realizes_the_planned_net_to_the_cent() {
    let r = run("target");
    assert_eq!(r.exit, ExitReason::Target);
    close(r.net_quote, 7.7982, 1e-4);
    close(r.net_bps, 25.99, 0.005);
    assert_eq!(r.cost_reconciliation, Reconciliation::WithinTolerance);
    assert_eq!(r.loss_beyond_plan_quote, 0.0);
}

#[test]
fn stop_trade_loses_the_planned_worst_case_within_one_clock_step() {
    let r = run("stop");
    assert_eq!(r.exit, ExitReason::VenueStop);
    close(r.net_quote, -6.8991, 0.02);
    assert!(r.loss_beyond_plan_quote < 0.02);
    assert_eq!(r.cost_reconciliation, Reconciliation::WithinTolerance);
}

#[test]
fn timeout_trade_closes_at_the_horizon_as_taker() {
    let r = run("timeout");
    assert_eq!(r.exit, ExitReason::Tier0(ActionReason::DeadlineReached));
    assert_eq!(r.holding_us, 600 * S);
    close(
        r.net_quote,
        1.8 - 0.6 - 0.0005 * 0.030 * 100_060.0 - 0.000_000_5 * 0.030 * 100_060.0,
        1e-6,
    );
    assert_eq!(r.held_past_deadline_us, 0);
}

#[test]
fn blind_window_with_confirmed_stop_holds_and_still_reaches_the_target() {
    let r = run("blind-hold-then-target");
    assert_eq!(
        r.exit,
        ExitReason::Target,
        "V1 would have exited at the first blind tick"
    );
    assert_eq!(r.held_blind_us, 180 * S);
    close(r.net_quote, 7.7982, 1e-4);
    assert!(
        r.max_adverse_bps < -9.0,
        "the dip happened while blind and was held"
    );
}

#[test]
fn deadline_while_blind_defers_the_close_until_observability_returns() {
    let r = run("blind-past-deadline");
    assert_eq!(r.exit, ExitReason::Tier0(ActionReason::DeadlineReached));
    assert_eq!(r.holding_us, 660 * S);
    assert_eq!(r.held_past_deadline_us, 60 * S);
}

#[test]
fn venue_stop_fires_while_the_local_process_is_blind() {
    let r = run("blind-stop-at-venue");
    assert_eq!(r.exit, ExitReason::VenueStop);
    close(r.net_quote, -6.8991, 0.02);
    assert!(r.held_blind_us > 30 * S);
}

#[test]
fn rejected_protection_exits_at_once_and_silent_venue_at_the_deadline() {
    let rejected = run("protection-rejected");
    assert_eq!(
        rejected.exit,
        ExitReason::Tier0(ActionReason::ProtectionNotConfirmed)
    );
    assert_eq!(rejected.holding_us, 200_000);
    let silent = run("venue-silent");
    assert_eq!(
        silent.exit,
        ExitReason::Tier0(ActionReason::ProtectionNotConfirmed)
    );
    assert_eq!(silent.holding_us, 2_100_000);
    assert_eq!(silent.unprotected_us, silent.holding_us);
    for r in [rejected, silent] {
        assert!(
            r.net_quote > -2.2 && r.net_quote < -2.0,
            "only costs are lost: {}",
            r.net_quote
        );
    }
}

#[test]
fn gapped_stop_loses_more_than_the_plan_and_reports_it() {
    let r = run("gapped-stop");
    assert_eq!(r.exit, ExitReason::VenueStop);
    close(r.gross_quote, -13.8, 1e-9);
    assert!(
        r.loss_beyond_plan_quote > 8.9,
        "open risk RA1 is measured: {}",
        r.loss_beyond_plan_quote
    );
    assert_eq!(
        r.cost_reconciliation,
        Reconciliation::WithinTolerance,
        "costs still reconcile"
    );
}

#[test]
fn short_trade_mirrors_the_long_target() {
    let r = run("short-target");
    assert_eq!(r.exit, ExitReason::Target);
    close(r.net_quote, 9.0 - 0.6 - 0.0002 * 0.030 * 99_700.0, 1e-6);
}

#[test]
fn every_scenario_reports_unavailable_entry_never_approved() {
    for s in catalogue() {
        let mut session = Session::new(reference_terms(), START_US);
        let r = run_trade(&mut session, &s).unwrap();
        assert_eq!(r.entry_class, VerdictClass::Unavailable, "{}", s.name);
    }
}

#[test]
fn third_stop_of_the_day_opens_the_daily_breaker_and_blocks_the_next_entry() {
    let mut session = Session::new(reference_terms(), START_US);
    for _ in 0..3 {
        assert_eq!(
            run_trade(&mut session, &scenario("stop")).unwrap().exit,
            ExitReason::VenueStop
        );
    }
    let blocked = run_trade(&mut session, &scenario("target")).unwrap();
    assert_eq!(
        (blocked.entry_class, blocked.exit),
        (VerdictClass::Vetoed, ExitReason::NotOpened)
    );
    assert_eq!(blocked.net_quote, 0.0);
    // The next UTC day the daily breaker is closed again.
    session.now_us += 86_400 * S;
    assert_eq!(
        run_trade(&mut session, &scenario("target")).unwrap().exit,
        ExitReason::Target
    );
}

#[test]
fn simulation_is_deterministic() {
    for s in catalogue() {
        assert_eq!(run(s.name), run(s.name));
    }
}
