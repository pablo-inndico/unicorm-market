#![cfg(test)]
use crate::{Algorithm, CandidateRow, CandidateStore};
use v2_entry_signals::PathOutcome;
use v2_risk_contracts::TradeSide;

fn row(algorithm: Algorithm, side: TradeSide, at_us: u64) -> CandidateRow {
    CandidateRow {
        at_us,
        algorithm,
        side,
        signal_value: 3.1,
        signal_detail: "z 3.10".to_owned(),
        mid: 50_000.0,
        spread_bps: 0.02,
        sigma_bps: 20.0,
        target_bps: 30.0,
        stop_bps: 20.0,
        decision: "Vetoed",
        blocked_by: Some("NetUtility".to_owned()),
        ..CandidateRow::default()
    }
}

#[test]
fn resolved_outcomes_come_back_in_resolution_order_for_the_calibration() {
    let store = CandidateStore::in_memory().unwrap();
    let first = store
        .insert(&row(Algorithm::Ofi, TradeSide::Long, 10))
        .unwrap();
    let second = store
        .insert(&row(Algorithm::Sweep, TradeSide::Short, 20))
        .unwrap();
    let third = store
        .insert(&row(Algorithm::Ofi, TradeSide::Long, 30))
        .unwrap();
    store
        .resolve(second, PathOutcome::Stop, 100, -20.0, -5.0)
        .unwrap();
    let timeout = PathOutcome::Timeout { return_bps: 4.5 };
    store.resolve(first, timeout, 200, 4.5, -1.0).unwrap();
    store
        .resolve(third, PathOutcome::Censored, 300, 0.0, 0.0)
        .unwrap();
    assert_eq!(
        store.resolved_outcomes().unwrap(),
        vec![
            (Algorithm::Sweep, TradeSide::Short, PathOutcome::Stop),
            (Algorithm::Ofi, TradeSide::Long, timeout),
        ],
        "censored paths never feed the calibration"
    );
}

#[test]
fn unresolved_paths_of_a_previous_process_are_censored() {
    let store = CandidateStore::in_memory().unwrap();
    let open = store
        .insert(&row(Algorithm::Ofi, TradeSide::Long, 10))
        .unwrap();
    let done = store
        .insert(&row(Algorithm::Ofi, TradeSide::Long, 20))
        .unwrap();
    store
        .resolve(done, PathOutcome::Target, 50, 30.0, 6.0)
        .unwrap();
    assert_eq!(store.censor_unresolved(99).unwrap(), 1);
    assert_eq!(store.outcome_of(open).unwrap().as_deref(), Some("Censored"));
    assert_eq!(store.outcome_of(done).unwrap().as_deref(), Some("Target"));
}

#[test]
fn the_open_candidate_survives_until_its_trade_is_linked() {
    let store = CandidateStore::in_memory().unwrap();
    let id = store
        .insert(&row(Algorithm::Sweep, TradeSide::Short, 10))
        .unwrap();
    assert_eq!(store.open_candidate().unwrap(), None);
    store.set_open_candidate(id).unwrap();
    assert_eq!(store.open_candidate().unwrap(), Some(id));
    store.link_trade(id, 7).unwrap();
    assert_eq!(store.open_candidate().unwrap(), None);
    assert_eq!(store.trade_of(id).unwrap(), Some(7));
}
