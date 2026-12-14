//! Published records reach the named file; nothing is written without one.
use v2_direction_store::SqliteDirectionLog;
use v2_runtime_core::EvidenceSnapshot;

use super::{DirectionLog, LogCounts, keep};
use crate::direction_owner::DirectionOwner;
use crate::direction_owner::spec::{depth, market, operation};

/// Publishes one record per second for `seconds` and lets the owner go.
fn publish(path: Option<&std::path::Path>, seconds: u64) -> DirectionLog {
    let settings = operation("direction.mode = measure");
    let (mut owner, reader) = DirectionOwner::start(settings.clone()).unwrap();
    let log = keep(reader, path, &settings);
    let evidence = EvidenceSnapshot::unavailable();
    for second in 0..seconds {
        let after_us = second * 1_000_000;
        owner.observe(&depth(after_us), &market(after_us), &evidence);
    }
    log
}

#[test]
fn published_records_are_written_to_the_named_file_and_read_back_from_it() {
    let name = format!("v2-direction-log-spec-{}.sqlite", std::process::id());
    let path = std::env::temp_dir().join(name);
    let _ = std::fs::remove_file(&path);
    let counts = publish(Some(&path), 6).finish();
    let expected = LogCounts {
        published: 6,
        dropped: 0,
        written: 6,
        failed: 0,
    };
    assert_eq!(counts, expected);
    let connection = rusqlite_open(&path);
    let records = connection.records().unwrap();
    let _ = std::fs::remove_file(&path);
    assert_eq!(records.len(), 6);
    assert!(
        records
            .windows(2)
            .all(|pair| pair[1].instant_us - pair[0].instant_us == 1_000_000)
    );
    assert_eq!(records[5].pieces.len(), 40);
    assert_eq!(records[0].reference_price, Some(100.0));
}

fn rusqlite_open(path: &std::path::Path) -> SqliteDirectionLog {
    SqliteDirectionLog::open(path).unwrap()
}

#[test]
fn without_a_named_file_the_records_are_only_held() {
    let log = publish(None, 3);
    assert!(matches!(log, DirectionLog::Held(_)));
    let expected = LogCounts {
        published: 3,
        dropped: 0,
        written: 0,
        failed: 0,
    };
    assert_eq!(log.finish(), expected);
}

#[test]
fn runtime_budget_suspends_direction_log_while_evidence_keeps_processing() {
    use crate::evidence_pipeline::EvidenceWorkItem;
    use std::{
        fs,
        process::Command,
        time::{Duration, Instant},
    };
    use v2_runtime_core::{ContextAggregator, SettingsCandidate, SettingsPort};

    const CHILD: &str = "V2_QA_SUSPENDED_DIRECTION_TEST";
    if std::env::var_os(CHILD).is_some() {
        let (pipeline, keep) = crate::operation_binding::start_evidence(8)
            .expect("optional log failure must preserve evidence startup");
        let log = keep.direction_log.expect("direction measurement enabled");
        let mut candidate = SettingsCandidate::minimal("BTCUSDT");
        candidate.dataset_policy.enabled = false;
        let settings = SettingsPort::new().apply(candidate).unwrap();
        let context = ContextAggregator::from_settings(Some(settings.clone())).snapshot();
        for at in [0, 1_000_000] {
            pipeline.try_publish(EvidenceWorkItem {
                event: depth(at),
                market: market(at),
                settings: settings.clone(),
                context: context.clone(),
            });
        }
        let deadline = Instant::now() + Duration::from_secs(2);
        while pipeline.status().processing.count < 2 {
            assert!(
                Instant::now() < deadline,
                "canonical evidence worker stalled"
            );
            std::thread::sleep(Duration::from_millis(1));
        }
        assert_eq!(pipeline.status().queue.drops, 0);
        // Closing ingress flushes the final sample from the optional reorder buffer.
        drop(pipeline);
        while log.counts().dropped < 2 {
            assert!(
                Instant::now() < deadline,
                "direction publications did not drain"
            );
            std::thread::sleep(Duration::from_millis(1));
        }
        assert_eq!(
            log.counts(),
            LogCounts {
                published: 0,
                dropped: 2,
                written: 0,
                failed: 0
            }
        );
        return;
    }

    let folder = std::env::temp_dir().join(format!("qa-start-budget-{}", std::process::id()));
    fs::create_dir(&folder).unwrap();
    let service = folder.join("service.log");
    fs::File::create(&service)
        .unwrap()
        .set_len(32 * 1024 + 1)
        .unwrap();
    let settings = folder.join("operation.settings");
    fs::write(
        &settings,
        "direction.mode = measure\nretention.run_bytes = 2097152",
    )
    .unwrap();
    let db = folder.join("direction.sqlite");
    let child = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            std::thread::current().name().unwrap(),
            "--nocapture",
        ])
        .env(CHILD, "1")
        .env("V2_OPERATION_SETTINGS_PATH", &settings)
        .env("V2_DIRECTION_LOG_PATH", &db)
        .env_remove("V2_FLOW_STATUS_PATH")
        .env_remove("V2_ENTRY_FLOW_PATH")
        .env("V2_DATASET_PATH", folder.join("disabled-dataset"))
        .output()
        .unwrap();
    let stderr = String::from_utf8(child.stderr).unwrap();
    assert!(child.status.success(), "{stderr}");
    assert!(
        stderr.contains("direction log suspended")
            && stderr.contains("service.log exceeds metadata allowance"),
        "{stderr}"
    );
    assert!(
        !db.exists(),
        "startup must preflight before schema creation"
    );
    assert_eq!(fs::metadata(&service).unwrap().len(), 32 * 1024 + 1);
    fs::remove_file(settings).unwrap();
    fs::remove_file(service).unwrap();
    fs::remove_dir(folder).unwrap();
}
