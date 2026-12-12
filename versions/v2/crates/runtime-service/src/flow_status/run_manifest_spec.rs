use crate::direction_owner::spec::{depth, market, operation};
use crate::evidence_pipeline::EvidenceWorkItem;
use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::Arc,
    time::{Duration, Instant},
};
use v2_runtime_core::{ContextAggregator, FileSettingsRepository, SettingsCandidate, SettingsPort};

const CHILD: &str = "V2_QA_MANIFEST_TEST_DIR";
const RESTART: &str = "V2_QA_MANIFEST_RESTART";
const OP: &str =
    "direction.mode = measure\nexecution.mode = shadow\nexecution.status_period_us = 1000000";

struct Folder(PathBuf);
impl Folder {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("qa-manifest-{}-{name}", std::process::id()));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
}
impl Drop for Folder {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

fn saved(path: &Path, pair: &str) -> v2_runtime_core::SharedSettingsSnapshot {
    let mut candidate = SettingsCandidate::minimal(pair);
    candidate.dataset_policy.enabled = false;
    SettingsPort::new()
        .apply_persisted(
            candidate,
            &FileSettingsRepository::new(path.join("settings.snapshot")),
        )
        .unwrap()
}

#[test]
fn a_new_measurement_run_publishes_the_manifest_used_by_the_report() {
    if let Some(path) = std::env::var_os(CHILD) {
        let path = Path::new(&path);
        fs::write(path.join("operation.settings"), OP).unwrap();
        let applied = saved(path, "BTCUSDT");
        let (pipeline, _keep) = crate::operation_binding::start_evidence(32).unwrap();
        let op = operation(OP);
        let scope = v2_direction_host::measurement_scope(&applied, &op);
        for n in 0..8 {
            pipeline.try_publish(EvidenceWorkItem {
                event: depth(n * 1_000_000),
                market: market(n * 1_000_000),
                context: ContextAggregator::from_settings(Some(applied.clone())).snapshot(),
                settings: Arc::clone(&applied),
            });
        }
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            let status = fs::read(path.join("status.json"))
                .ok()
                .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok());
            if status.as_ref().is_some_and(|s| {
                s["measurement_scope"] == scope && s["last_event_exchange_us"].is_u64()
            }) {
                if std::env::var_os(RESTART).as_deref() == Some(std::ffi::OsStr::new("yes")) {
                    assert!(
                        !path.join("run.json").exists(),
                        "existing databases cannot acquire a missing run identity"
                    );
                    break;
                }
                let manifest: serde_json::Value = serde_json::from_slice(
                    &fs::read(path.join("run.json"))
                        .expect("a fresh scoped run must publish its own manifest"),
                )
                .unwrap();
                assert_eq!(
                    manifest["general_settings_snapshot_fingerprint"],
                    applied.fingerprint().to_string()
                );
                assert_eq!(
                    manifest["operation_settings_fingerprint"],
                    op.fingerprint().to_string()
                );
                break;
            }
            assert!(
                Instant::now() < deadline,
                "runtime did not publish a bound status: {status:?}"
            );
            std::thread::sleep(Duration::from_millis(10));
        }
        return;
    }
    let folder = Folder::new("runtime");
    run_child(&folder, false);
    let manifest = folder.0.join("run.json");
    assert!(manifest.is_file());
    fs::remove_file(&manifest).unwrap();
    fs::remove_file(folder.0.join("status.json")).unwrap();
    run_child(&folder, true);
    assert!(!manifest.exists());
}

fn run_child(folder: &Folder, restart: bool) {
    let test = std::thread::current().name().unwrap().to_owned();
    let mut child = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", &test])
        .env(CHILD, &folder.0)
        .env(RESTART, if restart { "yes" } else { "no" })
        .env("V2_SETTINGS_PATH", folder.0.join("settings.snapshot"))
        .env(
            "V2_OPERATION_SETTINGS_PATH",
            folder.0.join("operation.settings"),
        )
        .env("V2_DIRECTION_LOG_PATH", folder.0.join("direction.sqlite"))
        .env("V2_ENTRY_FLOW_PATH", folder.0.join("entry-flow.sqlite"))
        .env("V2_FLOW_STATUS_PATH", folder.0.join("status.json"))
        .env("V2_DATASET_PATH", folder.0.join("unused-dataset"))
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(12);
    while child.try_wait().unwrap().is_none() {
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            panic!("runtime manifest test exceeded the startup deadline");
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    let output = child.wait_with_output().unwrap();
    assert!(
        output.status.success(),
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

struct Inputs {
    dir: Folder,
    operation: v2_operation_settings::SharedOperationSnapshot,
    scope: String,
}

impl Inputs {
    fn new(name: &str) -> Self {
        let dir = Folder::new(name);
        fs::write(dir.0.join("operation.settings"), OP).unwrap();
        let snapshot = saved(&dir.0, "BTCUSDT");
        let operation = operation(OP);
        let scope = v2_direction_host::measurement_scope(&snapshot, &operation);
        Self {
            dir,
            operation,
            scope,
        }
    }
    fn prepare(&self) -> Option<super::RunManifest> {
        let root = &self.dir.0;
        super::RunManifest::prepare(
            &self.operation,
            Some(&root.join("status.json")),
            Some(&root.join("direction.sqlite")),
            Some(&root.join("entry-flow.sqlite")),
        )
    }
}

#[test]
fn preexisting_status_database_journal_or_manifest_is_never_attested() {
    let inputs = Inputs::new("resumed");
    for name in [
        "status.json",
        "status.json.tmp",
        "direction.sqlite",
        "direction.sqlite-wal",
        "entry-flow.sqlite",
        "entry-flow.sqlite-journal",
        "run.json.init",
        "run.json",
    ] {
        let path = inputs.dir.0.join(name);
        fs::write(&path, b"prior run").unwrap();
        assert!(inputs.prepare().is_none(), "{name}");
        assert_eq!(fs::read(&path).unwrap(), b"prior run");
        fs::remove_file(path).unwrap();
    }
}

#[test]
fn malformed_missing_foreign_oversized_and_split_folder_inputs_fail_closed() {
    let inputs = Inputs::new("unverified");
    let root = &inputs.dir.0;
    assert!(
        super::RunManifest::prepare(
            &inputs.operation,
            Some(&root.join("status.json")),
            Some(&root.join("other.sqlite")),
            Some(&root.join("entry-flow.sqlite"))
        )
        .is_none()
    );
    assert!(
        super::RunManifest::prepare(
            &inputs.operation,
            Some(&root.join("status.json")),
            Some(&root.join("direction.sqlite")),
            None
        )
        .is_none()
    );
    let saved_op = root.join("operation.settings");
    fs::write(&saved_op, "direction.mode = measure").unwrap();
    assert!(inputs.prepare().is_none());
    fs::remove_file(&saved_op).unwrap();
    assert!(inputs.prepare().is_none());
    fs::write(&saved_op, OP).unwrap();
    let snapshot = root.join("settings.snapshot");
    fs::write(&snapshot, "invalid").unwrap();
    assert!(inputs.prepare().is_none());
    fs::File::create(&snapshot)
        .unwrap()
        .set_len(super::MAX_INPUT + 1)
        .unwrap();
    assert!(inputs.prepare().is_none());
    fs::remove_file(&snapshot).unwrap();
    assert!(inputs.prepare().is_none());
    assert!(!root.join("run.json").exists());
}

#[test]
fn a_foreign_first_instrument_cannot_be_attested_by_a_later_matching_binding() {
    let inputs = Inputs::new("foreign-first");
    let manifest = inputs.prepare().unwrap();
    let eth = SettingsPort::new()
        .apply(SettingsCandidate::minimal("ETHUSDT"))
        .unwrap();
    let foreign = v2_direction_host::measurement_scope(&eth, &inputs.operation);
    manifest.bind(&foreign);
    manifest.bind(&inputs.scope);
    manifest.publish(Some(&inputs.scope)).unwrap();
    assert!(!inputs.dir.0.join("run.json").exists());
}

#[test]
fn an_external_manifest_winning_after_preflight_is_preserved_byte_for_byte() {
    let inputs = Inputs::new("external");
    let manifest = inputs.prepare().unwrap();
    let path = inputs.dir.0.join("run.json");
    manifest.bind(&inputs.scope);
    fs::write(&path, b"supervisor metadata").unwrap();
    manifest.publish(Some(&inputs.scope)).unwrap();
    assert_eq!(fs::read(&path).unwrap(), b"supervisor metadata");
    assert!(!inputs.dir.0.join("run.json.init").exists());
    // Deleting metadata from an existing run must not trigger reattestation.
    fs::remove_file(&path).unwrap();
    manifest.publish(Some(&inputs.scope)).unwrap();
    assert!(!path.exists());
}
