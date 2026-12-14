//! Provenance, coverage and concurrent reads through the report executable.
#[path = "support/placements.rs"]
mod placements;
mod support;
use serde_json::json;
use std::fs;
use support::{CHAIN_LOG, CUTOFF, DIRECTION_LOG, OP, Run, SETTINGS, STATUS, STEP};
use v2_direction_store::{LogSink, SqliteDirectionLog};
use v2_execution_store::{FlowSink, SqliteFlowLog};
use v2_runtime_core::{FileSettingsRepository, SettingsCandidate, SettingsPort};

#[test]
fn verified_report_uses_the_retained_range_and_saved_fee_schedule() {
    let run = Run::new();
    use v2_entry_flow::{
        Direction, FlowRecord, PassiveOrder, PassiveResolved, PathOutcome, Source,
    };
    let terminal = PassiveResolved {
        resolved_at_us: CUTOFF,
        order: PassiveOrder {
            source: Source::Fusion,
            side: Direction::Up,
            placed_at_us: STEP,
            limit_price: 99.95,
            target_bps: 30.0,
            stop_bps: 10.0,
        },
        filled_at_us: Some(STEP + 1),
        outcome: Some(PathOutcome::Target),
    };
    SqliteFlowLog::open(&run.folder.join(CHAIN_LOG), run.fp)
        .unwrap()
        .append(&FlowRecord::Passive(terminal))
        .unwrap();
    let contents = || {
        let mut files: Vec<_> = fs::read_dir(&run.folder)
            .unwrap()
            .map(|e| {
                let e = e.unwrap();
                (e.file_name(), fs::read(e.path()).unwrap())
            })
            .collect();
        files.sort();
        files
    };
    let before = contents();
    let text = run.text();
    for line in [
        "status writer counts: direction=45 chain=0",
        "rows=32 ids=9..40 high_water_id=45",
        "observed_us=540000000..2400000000 truncated=true",
        "rows=1 ids=1..1 high_water_id=1",
        "Returned row counts passive=1",
        "passive  placement_rows=0 pending_or_unobserved=0 terminal_rows=1 orphan_terminals=1 candidate_placement_unknown=0 observed_fills=1 observed_nonfills=0 target=1 stop=0 timeout=0 censored=0 mean_gross_bps=+30.00",
        "Resting exit costs and net return unavailable.",
        "trades=0",
        "hit=100.0%",
        "maker_fee_bps=1.25",
        "taker_fee_bps=6.75",
    ] {
        assert!(text.contains(line), "{line}\n{text}");
    }
    assert_eq!(contents(), before);
}

#[test]
fn missing_invalid_unreadable_or_foreign_settings_keep_only_raw_status_and_counts() {
    for name in [SETTINGS, "settings.snapshot", "run.json", STATUS] {
        let run = Run::new();
        let file = run.folder.join(name);
        fs::remove_file(&file).unwrap();
        run.assert_unavailable(name);
        assert!(!file.exists());
        fs::create_dir(&file).unwrap(); // read(2) fails even for a privileged test runner.
        run.assert_unavailable(name);
        fs::remove_dir(&file).unwrap();
        fs::write(&file, b"invalid metadata").unwrap();
        run.assert_unavailable(name);
        if name != STATUS {
            assert!(
                run.text()
                    .contains("status writer counts: direction=45 chain=0")
            );
        }
    }
    let run = Run::new();
    fs::write(run.folder.join(SETTINGS), "retention.report_rows = 64").unwrap();
    run.assert_unavailable(SETTINGS);
    fs::write(run.folder.join(SETTINGS), OP).unwrap();
    SettingsPort::new()
        .apply_persisted(
            SettingsCandidate::minimal("ETHUSDT"),
            &FileSettingsRepository::new(run.folder.join("settings.snapshot")),
        )
        .unwrap();
    run.assert_unavailable("settings.snapshot");
}

#[test]
fn oversized_or_legacy_metadata_cannot_authorize_tables() {
    let run = Run::new();
    let manifest = fs::read(run.folder.join("run.json")).unwrap();
    fs::write(run.folder.join("run.json"), "{}").unwrap();
    run.assert_unavailable("run.json");
    fs::write(run.folder.join("run.json"), manifest).unwrap();
    fs::write(run.folder.join("settings.snapshot"), vec![b' '; 1_048_577]).unwrap();
    run.assert_unavailable("metadata limit");
}

#[test]
fn row_provenance_failure_is_local_to_its_table() {
    for wrong_scope in [true, false] {
        let run = Run::new();
        let mut r = run.record(CUTOFF);
        if !wrong_scope {
            r.settings_fingerprint ^= 1;
        }
        SqliteDirectionLog::open(&run.folder.join(DIRECTION_LOG))
            .unwrap()
            .append_scoped(&r, Some(if wrong_scope { "other" } else { &run.key }))
            .unwrap();
        let text = run.text();
        assert!(
            text.contains("statistics unavailable") && text.contains("no rows yet"),
            "{text}"
        );
        assert!(!text.contains("mean_bps="), "{text}");
    }
    let run = Run::new();
    let path = run.folder.join(CHAIN_LOG);
    fs::remove_file(&path).unwrap();
    for missing in [true, false] {
        if !missing {
            SqliteFlowLog::open(&path, run.fp)
                .unwrap()
                .claim_scope("foreign")
                .unwrap();
        }
        let text = run.text();
        assert!(
            text.contains("hit=100.0%") && text.contains("statistics unavailable"),
            "{text}"
        );
        assert!(!text.contains("no rows yet"), "{text}");
        assert_eq!(path.exists(), !missing);
    }
}

#[test]
fn status_scope_fingerprint_and_observation_cutoff_are_each_required() {
    let run = Run::new();
    let path = run.folder.join(STATUS);
    let valid: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    for (field, value) in [
        ("settings_fingerprint", json!("another operation")),
        ("measurement_scope", json!("another instrument")),
        ("last_event_exchange_us", json!(null)),
        ("last_event_exchange_us", json!(u64::MAX)),
    ] {
        let mut changed = valid.clone();
        changed[field] = value;
        fs::write(&path, changed.to_string()).unwrap();
        run.assert_unavailable(STATUS);
        assert!(
            run.text()
                .contains("status writer counts: direction=45 chain=0")
        );
    }
}

#[test]
fn missing_direction_log_preserves_verified_chain_and_creates_no_database() {
    let run = Run::new();
    let path = run.folder.join(DIRECTION_LOG);
    fs::remove_file(&path).unwrap();
    let text = run.text();
    assert!(
        text.contains("statistics unavailable")
            && text.contains(DIRECTION_LOG)
            && text.contains("no rows yet"),
        "{text}"
    );
    assert!(!text.contains("mean_bps="));
    assert!(!path.exists());
}

fn resolved(observed_us: u64) -> v2_entry_flow::FlowRecord {
    use v2_entry_flow::{Direction, FlowRecord, PathOutcome, Resolved, Source};
    FlowRecord::Resolved(Resolved {
        source: Source::Fusion,
        side: Direction::Up,
        opened_at_us: STEP,
        resolved_at_us: observed_us,
        outcome: PathOutcome::Target,
    })
}

#[test]
fn shadow_outcomes_use_resolution_time_and_reject_a_foreign_row() {
    let run = Run::new();
    let path = run.folder.join(CHAIN_LOG);
    {
        let mut log = SqliteFlowLog::open(&path, run.fp).unwrap();
        log.append(&resolved(CUTOFF)).unwrap();
        log.append(&resolved(CUTOFF + 1)).unwrap();
    }
    let text = run.text();
    assert!(
        text.contains(
            "rows=1 ids=1..1 high_water_id=2 observed_us=2400000000..2400000000 truncated=false"
        ),
        "{text}"
    );
    assert!(text.contains("Returned row counts resolved=1"), "{text}");
    // A foreign record in an otherwise correctly claimed file invalidates only the chain.
    SqliteFlowLog::open(&path, run.fp ^ 1)
        .unwrap()
        .append(&resolved(CUTOFF))
        .unwrap();
    let text = run.text();
    assert!(
        text.contains("hit=100.0%")
            && text.contains("statistics unavailable")
            && text.contains("foreign Shadow record"),
        "{text}"
    );
    assert!(!text.contains("closed simulated trades"));
}

#[test]
fn concurrent_backdated_commits_have_one_possible_pair_of_high_water_marks() {
    use std::sync::mpsc;
    let run = Run::new();
    std::thread::scope(|threads| {
        let (start, started) = mpsc::sync_channel(0);
        let (stop, stopped) = mpsc::channel::<()>();
        let fixture = &run;
        let writer = threads.spawn(move || {
            let mut direction =
                SqliteDirectionLog::open(&fixture.folder.join(DIRECTION_LOG)).unwrap();
            let mut chain =
                SqliteFlowLog::open(&fixture.folder.join(CHAIN_LOG), fixture.fp).unwrap();
            start.send(()).unwrap();
            // Direction commits first in each pair. Both times are eligible even
            // for the original status, so an exchange-time filter alone cannot pin them.
            for n in 1..=2048 {
                if stopped.try_recv() != Err(mpsc::TryRecvError::Empty) {
                    break;
                }
                direction
                    .append_scoped(&fixture.record(CUTOFF - n), Some(&fixture.key))
                    .unwrap();
                chain.append(&resolved(CUTOFF - n)).unwrap();
            }
        });
        started.recv().unwrap();
        let mut latest_chain = 0;
        for _ in 0..8 {
            let text = run.text();
            let marks: Vec<u64> = text
                .lines()
                .filter(|line| line.starts_with("rows="))
                .map(|line| {
                    line.split_whitespace()
                        .find_map(|f| f.strip_prefix("high_water_id="))
                        .unwrap()
                        .parse()
                        .unwrap()
                })
                .collect();
            let [d, c] = marks.as_slice() else {
                panic!("{text}")
            };
            assert!(*d >= 45);
            let direction_pairs = d - 45;
            assert!(
                *c <= direction_pairs && direction_pairs <= c + 1,
                "impossible committed pair: {marks:?}"
            );
            assert!(*c >= latest_chain);
            latest_chain = *c;
        }
        assert!(latest_chain > 0, "writer did not advance");
        drop(stop);
        writer.join().unwrap();
    });
}

#[test]
fn retention_that_erases_the_status_window_is_reported_without_scoring_it() {
    let run = Run::new();
    let settings = v2_operation_settings::OperationCandidate::parse(OP)
        .unwrap()
        .accept(1)
        .unwrap();
    let future = CUTOFF + settings.retention.window_us + 10 * STEP;
    let path = run.folder.join(DIRECTION_LOG);
    let mut db = SqliteDirectionLog::open_bounded(&path, &settings).unwrap();
    db.append_scoped(&run.record(future), Some(&run.key))
        .unwrap();
    let text = run.text();
    assert!(
        text.contains("rows=0 ids=none high_water_id=46 observed_us=none truncated=true"),
        "{text}"
    );
    assert!(
        text.contains("no retained rows through the exchange cutoff"),
        "{text}"
    );
    assert!(!text.contains("mean_bps="), "{text}");
}
