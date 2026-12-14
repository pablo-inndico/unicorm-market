#![cfg(test)]
use crate::{Algorithm, CandidateRow, CandidateStore, ExitLab, LabEntry, LabFees};
use v2_entry_signals::PathOutcome;
use v2_operation_settings::{OperationCandidate, SharedOperationSnapshot};
use v2_risk_contracts::TradeSide;
use v2_risk_simulation::{PhantomExit, PolicyKind};

const SECOND: u64 = 1_000_000;
const START: u64 = 1_000_000 * SECOND;
const MID: f64 = 50_000.0;

fn settings() -> SharedOperationSnapshot {
    OperationCandidate::default().accept(1).unwrap()
}

fn lab() -> ExitLab {
    let fees = LabFees {
        maker_bps: 2.0,
        taker_bps: 5.0,
    };
    ExitLab::new(settings(), fees)
}

fn entry(candidate_id: i64, algorithm: Algorithm, side: TradeSide) -> LabEntry {
    LabEntry {
        candidate_id,
        algorithm,
        side,
        at_us: START,
        mid: MID,
        spread_bps: 0.02,
        target_bps: 60.0,
        stop_bps: 40.0,
        sigma_bps: 40.0,
    }
}

fn mid_at(return_bps: f64) -> f64 {
    MID * (1.0 + return_bps / 10_000.0)
}

/// Drives the lab every second along `path(seconds) -> return in bps`.
fn drive(lab: &mut ExitLab, seconds: std::ops::RangeInclusive<u64>, path: impl Fn(u64) -> f64) {
    for second in seconds {
        lab.tick(START + second * SECOND, mid_at(path(second)), 0.02, true);
    }
}

#[test]
fn a_followed_path_reports_every_policy_and_every_response_horizon() {
    let mut lab = lab();
    lab.follow(&entry(7, Algorithm::Ofi, TradeSide::Long));
    assert_eq!(lab.open(), 1);
    drive(&mut lab, 1..=599, |s| s as f64 / 100.0);
    assert_eq!(
        lab.finished().count(),
        0,
        "nothing ended before the deadline"
    );
    lab.resolve(7, PathOutcome::Timeout { return_bps: 6.0 });
    drive(&mut lab, 600..=600, |_| 6.0);
    let done: Vec<_> = lab.finished().collect();
    assert_eq!((done.len(), lab.open()), (1, 0));
    let followed = &done[0];
    assert!(!followed.censored);
    for (kind, result) in PolicyKind::ALL.iter().zip(followed.results) {
        let result = result.unwrap_or_else(|| panic!("{kind:?} has no result"));
        assert!(result.net_bps < result.gross_bps);
    }
    assert_eq!(followed.results[0].unwrap().exit, PhantomExit::Deadline);
    assert!(followed.responses.iter().all(Option::is_some));
    assert!((followed.responses[0].unwrap() - 0.01).abs() < 1e-6);
    assert!((followed.responses[7].unwrap() - 6.0).abs() < 1e-6);
    // One trace point per supervision cadence (5 s over 600 s).
    assert!(
        (118..=121).contains(&followed.trace.len()),
        "{}",
        followed.trace.len()
    );
    assert_eq!(lab.curve(Algorithm::Ofi).count(7), 1);
}

#[test]
fn a_short_candidate_is_followed_in_its_own_direction() {
    let mut lab = lab();
    lab.follow(&entry(1, Algorithm::Sweep, TradeSide::Short));
    drive(&mut lab, 1..=100, |s| -(s as f64));
    let done: Vec<_> = {
        lab.resolve(1, PathOutcome::Target);
        drive(&mut lab, 101..=101, |_| -101.0);
        lab.finished().collect()
    };
    assert_eq!(done[0].results[0].unwrap().exit, PhantomExit::Target);
}

#[test]
fn resolved_paths_teach_the_grid_and_score_it_against_the_prior() {
    let mut lab = lab();
    for id in 0..40 {
        lab.follow(&entry(id, Algorithm::Baseline, TradeSide::Long));
    }
    drive(&mut lab, 1..=30, |s| -(s as f64) * 1.4);
    for id in 0..40 {
        lab.resolve(id, PathOutcome::Stop);
    }
    let cells = lab.grid(TradeSide::Long).cells();
    let stops: u32 = cells.map(|(_, cell)| cell.stops).sum();
    assert_eq!(stops, 40, "each path taught the one time bin it visited");
    assert_eq!(lab.reliability(TradeSide::Long).scored(), 40);
    assert_eq!(lab.reliability(TradeSide::Short).scored(), 0);
    // A censored path teaches and scores nothing.
    lab.follow(&entry(99, Algorithm::Baseline, TradeSide::Long));
    drive(&mut lab, 31..=40, |_| 0.0);
    lab.resolve(99, PathOutcome::Censored);
    assert_eq!(lab.reliability(TradeSide::Long).scored(), 40);
    assert!(lab.finished().any(|f| f.candidate_id == 99 && f.censored));
}

#[test]
fn a_blind_interval_ends_the_following_without_inventing_results() {
    let mut lab = lab();
    lab.follow(&entry(3, Algorithm::Ofi, TradeSide::Long));
    drive(&mut lab, 1..=20, |_| 1.0);
    // The book was unreadable for far longer than the tolerated gap.
    drive(&mut lab, 400..=400, |_| 1.0);
    let done: Vec<_> = lab.finished().collect();
    assert!(done[0].censored);
    assert!(done[0].results.iter().all(Option::is_none));
}

#[test]
fn before_the_warm_up_every_policy_behaves_as_the_static_one() {
    let mut lab = lab();
    lab.follow(&entry(5, Algorithm::Ofi, TradeSide::Long));
    for second in 1..=600 {
        // A favourable run that would trigger the ratchet, then a slide.
        let r = if second < 200 {
            50.0
        } else {
            50.0 - (second - 200) as f64 * 0.2
        };
        lab.tick(START + second * SECOND, mid_at(r), 0.02, false);
    }
    lab.resolve(5, PathOutcome::Timeout { return_bps: -30.0 });
    lab.tick(START + 601 * SECOND, mid_at(-30.0), 0.02, false);
    let done: Vec<_> = lab.finished().collect();
    let net = |kind: usize| done[0].results[kind].unwrap().net_bps;
    assert_eq!(
        done[0].results[1].unwrap().exit,
        done[0].results[0].unwrap().exit
    );
    assert!((net(1) - net(0)).abs() < 1e-9);
    assert!((net(5) - net(0)).abs() < 1e-9);
}

#[test]
fn what_the_lab_learned_and_measured_survives_a_restart() {
    let store = CandidateStore::in_memory().unwrap();
    let row = CandidateRow {
        at_us: START,
        algorithm: Algorithm::Ofi,
        side: TradeSide::Long,
        decision: "Observed",
        context_bucket: "open",
        ..CandidateRow::default()
    };
    let id = store.insert(&row).unwrap();
    let mut first = lab();
    first.follow(&entry(id, Algorithm::Ofi, TradeSide::Long));
    drive(&mut first, 1..=599, |s| s as f64 / 100.0);
    first.resolve(id, PathOutcome::Timeout { return_bps: 6.0 });
    drive(&mut first, 600..=600, |_| 6.0);
    let horizons = settings().response.horizons_secs;
    for followed in first.finished() {
        store.save_followed(&followed, &horizons).unwrap();
    }
    store.save_learning(&first).unwrap();
    let count = |table: &str| -> i64 {
        let sql = format!("SELECT COUNT(*) FROM {table}");
        store
            .connection
            .query_row(&sql, [], |row| row.get(0))
            .unwrap()
    };
    assert_eq!(count("signal_exit_policy"), 7);
    assert_eq!(count("signal_response"), 8);
    assert!(count("signal_path_sample") >= 118);
    let (policies, mean_net): (i64, f64) = store
        .connection
        .query_row(
            "SELECT COUNT(*), AVG(net_bps_over_static) FROM signal_exit_policy_summary",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap();
    assert_eq!(policies, 7);
    assert!(mean_net.is_finite());
    let mut second = lab();
    store.restore_learning(&mut second).unwrap();
    assert_eq!(second.grid(TradeSide::Long), first.grid(TradeSide::Long));
    assert_eq!(
        second.reliability(TradeSide::Long),
        first.reliability(TradeSide::Long)
    );
    assert_eq!(second.curve(Algorithm::Ofi), first.curve(Algorithm::Ofi));
}
