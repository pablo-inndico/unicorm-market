#![cfg(test)]
use crate::{Algorithm, CandidateRow, CandidateStore};
use v2_entry_signals::{ContextBucket, MinuteBar, PathOutcome};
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
        context_bucket: "open",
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
            (
                Algorithm::Sweep,
                TradeSide::Short,
                ContextBucket::Open,
                PathOutcome::Stop
            ),
            (
                Algorithm::Ofi,
                TradeSide::Long,
                ContextBucket::Open,
                timeout
            ),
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

#[test]
fn rows_written_before_the_context_existed_restore_as_unknown() {
    let store = CandidateStore::in_memory().unwrap();
    let mut old = row(Algorithm::Ofi, TradeSide::Long, 10);
    old.context_bucket = "";
    let id = store.insert(&old).unwrap();
    store
        .resolve(id, PathOutcome::Target, 50, 30.0, 6.0)
        .unwrap();
    let outcomes = store.resolved_outcomes().unwrap();
    assert_eq!(outcomes[0].2, ContextBucket::Unknown);
}

#[test]
fn minute_bars_round_trip_oldest_first_and_overwrite_by_minute() {
    let store = CandidateStore::in_memory().unwrap();
    let bar = |minute, close| MinuteBar {
        minute,
        high: close + 1.0,
        low: close - 1.0,
        close,
        traded_quote: 10.0 * close,
        traded_base: 10.0,
    };
    store.save_bar(&bar(101, 50_010.0)).unwrap();
    store.save_bar(&bar(100, 50_000.0)).unwrap();
    store.save_bar(&bar(101, 50_020.0)).unwrap();
    assert_eq!(
        store.load_bars(100).unwrap(),
        vec![bar(100, 50_000.0), bar(101, 50_020.0)]
    );
    assert_eq!(store.load_bars(101).unwrap(), vec![bar(101, 50_020.0)]);
}

#[test]
fn linking_a_measured_trade_leaves_the_real_open_candidate_alone() {
    let store = CandidateStore::in_memory().unwrap();
    let real = store
        .insert(&row(Algorithm::Sweep, TradeSide::Short, 10))
        .unwrap();
    let measured = store
        .insert(&row(Algorithm::Ofi, TradeSide::Long, 20))
        .unwrap();
    store.set_open_candidate(real).unwrap();
    store.link_trade(measured, 3).unwrap();
    assert_eq!(store.open_candidate().unwrap(), Some(real));
}

#[test]
fn each_distinct_set_of_operation_settings_keeps_one_revision_and_its_text() {
    use v2_operation_settings::OperationCandidate;
    let store = CandidateStore::in_memory().unwrap();
    let defaults = OperationCandidate::default();
    assert_eq!(store.settings_revision(&defaults, 10).unwrap(), 1);
    assert_eq!(store.settings_revision(&defaults, 20).unwrap(), 1);
    let mut stricter = defaults;
    stricter.control.min_advantage_bps = 2.0;
    assert_eq!(store.settings_revision(&stricter, 30).unwrap(), 2);
    assert_eq!(store.settings_revision(&defaults, 40).unwrap(), 1);
    let mut decided = row(Algorithm::Ofi, TradeSide::Long, 50);
    decided.settings_revision = 2;
    decided.advantage_bps = Some(3.5);
    let id = store.insert(&decided).unwrap();
    let sql = "SELECT s.body, c.advantage_bps FROM signal_candidate c
               JOIN signal_operation_settings s ON s.revision = c.settings_revision
               WHERE c.candidate_id = ?1";
    let (body, advantage): (String, f64) = store
        .connection
        .query_row(sql, [id], |r| Ok((r.get(0)?, r.get(1)?)))
        .unwrap();
    assert_eq!(OperationCandidate::parse(&body).unwrap(), stricter);
    assert_eq!(advantage, 3.5);
}
