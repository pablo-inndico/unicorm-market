use super::*;
use v2_operation_settings::OperationCandidate;

#[test]
fn small_real_database_keeps_authority_pages_after_optional_full() {
    let folder = std::env::temp_dir().join(format!("qa-reserve-{}", std::process::id()));
    std::fs::create_dir(&folder).unwrap();
    let path = folder.join("entry-flow.sqlite");
    let settings = OperationCandidate::parse("retention.run_bytes = 2097152")
        .unwrap()
        .accept(1)
        .unwrap();
    let mut db = Connection::open(&path).unwrap();
    let policy = Retention::install(&db, &settings, Lane::Shadow).unwrap();
    db.execute_batch(
        "CREATE TABLE entry_flow_record(id INTEGER PRIMARY KEY, observed_us INTEGER, body BLOB);
        CREATE INDEX flow_observed ON entry_flow_record(observed_us);
        CREATE TABLE authority(body BLOB);",
    )
    .unwrap();
    let mut kept = 0;
    while kept < 100 {
        let result = policy.sample(&mut db, |tx| {
            tx.execute(
                "INSERT INTO entry_flow_record(observed_us,body) VALUES(1,zeroblob(8192))",
                [],
            )?;
            Ok::<_, rusqlite::Error>(())
        });
        if result.is_err() {
            break;
        }
        kept += 1;
    }
    assert!((1..100).contains(&kept));
    db.execute("INSERT INTO authority VALUES(zeroblob(32768))", [])
        .unwrap();
    assert!(std::fs::metadata(&path).unwrap().len() <= settings.retention.run_bytes / 8);
    drop(db);
    std::fs::remove_file(path).unwrap();
    std::fs::remove_dir(folder).unwrap();
}

#[test]
fn simultaneous_rollback_journals_and_metadata_fit_the_run_budget() {
    let folder = std::env::temp_dir().join(format!("qa-journals-{}", std::process::id()));
    std::fs::create_dir(&folder).unwrap();
    let keys = OperationCandidate::parse("retention.run_bytes = 2097152")
        .unwrap()
        .accept(1)
        .unwrap();
    let make = |name, lane: Lane| {
        let path = folder.join(name);
        let db = Connection::open(&path).unwrap();
        Retention::install(&db, &keys, lane).unwrap();
        db.execute("CREATE TABLE pages(data BLOB)", []).unwrap();
        let bytes = lane.main_bytes(keys.retention.run_bytes) - 3 * 4096;
        db.execute("INSERT INTO pages VALUES(zeroblob(?1))", [bytes])
            .unwrap();
        db
    };
    let a = make("direction.sqlite", Lane::Direction);
    let b = make("entry-flow.sqlite", Lane::Shadow);
    let names = [
        "status.json",
        "status.json.tmp",
        "service.log",
        "run.log",
        "operation.settings",
        "settings.snapshot",
        "settings.snapshot.tmp",
        "run.json",
    ];
    for name in names {
        std::fs::File::create(folder.join(name))
            .unwrap()
            .set_len(metadata_file_limit(keys.retention.run_bytes))
            .unwrap();
    }
    for db in [&a, &b] {
        db.execute_batch("BEGIN IMMEDIATE; UPDATE pages SET data=randomblob(length(data));")
            .unwrap();
    }
    let mut actual = 0;
    for entry in std::fs::read_dir(&folder).unwrap() {
        actual += entry.unwrap().metadata().unwrap().len();
    }
    for name in ["direction.sqlite-journal", "entry-flow.sqlite-journal"] {
        assert!(std::fs::metadata(folder.join(name)).unwrap().len() > 8192);
    }
    assert!(actual <= keys.retention.run_bytes);
    let check = || Retention::preflight(&folder.join("direction.sqlite"), &keys, Lane::Direction);
    check().unwrap();
    let manifest_temp = folder.join("run.json.init");
    std::fs::write(&manifest_temp, [1]).unwrap();
    assert!(
        check()
            .unwrap_err()
            .to_string()
            .contains("metadata budget exhausted")
    );
    std::fs::remove_file(manifest_temp).unwrap();
    for db in [a, b] {
        db.execute_batch("ROLLBACK").unwrap();
    }
    for name in names
        .into_iter()
        .chain(["direction.sqlite", "entry-flow.sqlite"])
    {
        std::fs::remove_file(folder.join(name)).unwrap();
    }
    std::fs::remove_dir(folder).unwrap();
}

#[test]
fn read_only_refuses_wal_without_recreating_sidecars() {
    let folder = std::env::temp_dir().join(format!("qa-read-{}", std::process::id()));
    std::fs::create_dir(&folder).unwrap();
    let path = folder.join("direction.sqlite");
    assert!(read_only(&path).is_err());
    let db = Connection::open(&path).unwrap();
    db.execute_batch("PRAGMA journal_mode=WAL; CREATE TABLE sample(id INTEGER);")
        .unwrap();
    drop(db);
    assert!(read_only(&path).is_err());
    assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 1);
    std::fs::remove_file(path).unwrap();
    std::fs::remove_dir(folder).unwrap();
}

#[test]
fn an_unbounded_legacy_file_cannot_spend_the_shadow_reserve_on_schema_migration() {
    let db = Connection::open_in_memory().unwrap();
    let settings = OperationCandidate::parse("retention.run_bytes = 2097152")
        .unwrap()
        .accept(1)
        .unwrap();
    db.execute_batch(
        "CREATE TABLE legacy(body BLOB); INSERT INTO legacy VALUES(zeroblob(147456));",
    )
    .unwrap();
    let policy = Retention::install(&db, &settings, Lane::Shadow).unwrap();
    assert!(policy.begin_schema(&db).is_err());
    assert_eq!(
        db.query_row("SELECT length(body) FROM legacy", [], |r| r
            .get::<_, u64>(0))
            .unwrap(),
        147456
    );
}

#[test]
fn oversized_legacy_value_is_refused_before_decoding_and_restores_connection_limits() {
    use rusqlite::limits::Limit;
    let db = Connection::open_in_memory().unwrap();
    db.execute_batch("CREATE TABLE legacy(v BLOB); INSERT INTO legacy VALUES(zeroblob(196608));")
        .unwrap();
    let original = db.limit(Limit::SQLITE_LIMIT_LENGTH);
    let read: rusqlite::Result<Vec<()>> =
        complete_rows(&db, "SELECT v FROM legacy LIMIT ?1", |_| {
            panic!("oversized value reached the decoder")
        });
    assert_eq!(
        read.unwrap_err().sqlite_error_code(),
        Some(rusqlite::ErrorCode::TooBig)
    );
    assert_eq!(db.limit(Limit::SQLITE_LIMIT_LENGTH), original);
}
