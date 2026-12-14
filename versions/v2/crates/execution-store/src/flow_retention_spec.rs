use super::*;
use crate::{flow_ledger_spec::stopped, flow_log_spec::candidate, flow_writer_spec::open_position};
use v2_entry_flow::{Resumption, Verdict};
use v2_operation_settings::OperationCandidate;

#[test]
fn optional_full_still_commits_close_and_restores_ledger_after_restart() {
    let settings =
        OperationCandidate::parse("retention.run_bytes = 2097152\nretention.window_us = 60000000")
            .unwrap()
            .accept(1)
            .unwrap();
    let fp = settings.fingerprint();
    let state = open_position(&settings);
    let t = state.opened_at_us;
    let folder = std::env::temp_dir().join(format!("qa-flow-budget-{}", std::process::id()));
    std::fs::create_dir(&folder).unwrap();
    let path = folder.join("entry-flow.sqlite");
    let mut log = SqliteFlowLog::open_bounded(&path, &settings).unwrap();
    log.acquire("s", t).unwrap();
    let mut opening = candidate(Verdict::Opened);
    if let FlowRecord::Candidate(c) = &mut opening {
        c.settings_fingerprint = fp;
    }
    log.transition("s", Some(&opening), Some(&state)).unwrap();
    // Big optional samples fill the small file in a few commits.
    use v2_risk_contracts::{MissingReason, RuleId, RuleOutcome};
    let mut sample = candidate(Verdict::Vetoed(vec![
        (
            RuleId::Spread,
            RuleOutcome::NotEvaluated {
                reason: MissingReason::UtilityUnknown
            }
        );
        1000
    ]));
    if let FlowRecord::Candidate(c) = &mut sample {
        c.settings_fingerprint = fp;
    }
    let mut inserted = 0;
    while inserted < 64 {
        match log.append(&sample) {
            Ok(()) => inserted += 1,
            Err(StoreError::Database(e)) if e.contains("full") => break,
            Err(e) => panic!("unexpected failure: {e:?}"),
        }
    }
    assert!((1..64).contains(&inserted));
    assert_eq!(log.open_position().unwrap(), Some(state));
    let trade = stopped(&settings, t);
    let closed = trade.closed_at_us;
    let fact = LedgerClose::of(&trade);
    log.transition("s", Some(&FlowRecord::Trade(Box::new(trade))), None)
        .unwrap();
    let before = SqliteFlowLog::report_page(&path, "s", fp, closed - 1, 64).unwrap();
    assert!(before.rows.iter().all(|r| r.kind != "trade"));
    assert!(before.coverage.high_water_id > before.coverage.last_id);
    let after = SqliteFlowLog::report_page(&path, "s", fp, closed, 64).unwrap();
    assert_eq!(after.rows.last().unwrap().at_us, t);
    assert_eq!(after.coverage.last_observed_us, Some(closed));
    log.lease(false).unwrap();
    drop(log);
    let mut log = SqliteFlowLog::open_bounded(&path, &settings).unwrap();
    assert_eq!(
        log.acquire("s", closed + 1).unwrap(),
        (None, LedgerStart::Restored(vec![fact]))
    );
    // An authoritative opening ages derived samples even if optional inserts
    // have suspended. Recovery facts use their independent ledger horizon.
    let later = closed + 61_000_000;
    if let FlowRecord::Candidate(c) = &mut opening {
        c.at_us = later;
    }
    let next = OpenState {
        opened_at_us: later,
        last_seen_us: later,
        ..state
    };
    log.transition("s", Some(&opening), Some(&next)).unwrap();
    let retained = SqliteFlowLog::report_page(&path, "s", fp, later, 64).unwrap();
    assert!(retained.coverage.truncated);
    assert_eq!(retained.rows.len(), 1);
    assert_eq!(log.open_position().unwrap(), Some(next));
    assert_eq!(
        log.ledger(later).unwrap(),
        LedgerStart::Restored(vec![fact])
    );
    drop(log);
    std::fs::remove_file(path).unwrap();
    std::fs::remove_dir(folder).unwrap();
}

#[test]
fn metadata_exhaustion_stops_samples_without_touching_oversized_or_unrelated_files() {
    let keys = OperationCandidate::parse("retention.run_bytes = 2097152")
        .unwrap()
        .accept(1)
        .unwrap();
    let folder = std::env::temp_dir().join(format!("qa-flow-logs-{}", std::process::id()));
    std::fs::create_dir(&folder).unwrap();
    let path = folder.join("entry-flow.sqlite");
    let mut store = SqliteFlowLog::open_bounded(&path, &keys).unwrap();
    let sentinel = folder.join("other.sqlite");
    std::fs::write(&sentinel, b"keep").unwrap();
    let service = folder.join("service.log");
    std::fs::File::create(&service)
        .unwrap()
        .set_len(keys.retention.run_bytes / 8 + 1)
        .unwrap();
    let sample = FlowRecord::Resumed(Resumption {
        at_us: 1,
        last_seen_us: 0,
        blind_us: 1,
    });
    assert!(store.append(&sample).is_err());
    assert!(store.rows().unwrap().is_empty());
    drop(store);
    assert!(SqliteFlowLog::open_bounded(&path, &keys).is_err());
    std::fs::remove_file(service).unwrap();
    let peer = folder.join("direction.sqlite");
    std::fs::File::create(&peer)
        .unwrap()
        .set_len(keys.retention.run_bytes)
        .unwrap();
    assert!(SqliteFlowLog::open_bounded(&path, &keys).is_err());
    assert_eq!(std::fs::read(sentinel.clone()).unwrap(), b"keep");
    assert_eq!(
        std::fs::metadata(&peer).unwrap().len(),
        keys.retention.run_bytes
    );
    for p in [sentinel, peer, path] {
        std::fs::remove_file(p).unwrap();
    }
    std::fs::remove_dir(folder).unwrap();
}
