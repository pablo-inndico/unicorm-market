//! New exporter proof only; artificial values never become market evidence.
use super::*;
use v2_runtime_core::{FileSettingsRepository, SettingsPort};
#[path = "../../../../../market-analysis/tests/study_common/mod.rs"]
mod samples;
#[test]
fn live_export_keeps_native_identity_is_idempotent_and_cannot_claim_admission() {
    let mut f = samples::fixture();
    let s = SettingsPort::new()
        .restore(&FileSettingsRepository::new(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../audits/evidence/live-validation-pilot-2026-12-04/settings.snapshot"
        )))
        .unwrap()
        .unwrap();
    let i = Arc::make_mut(&mut f.0);
    i.settings = s.clone();
    let p = i.context.as_mut().unwrap();
    p.settings = s.clone();
    let n = Arc::make_mut(&mut p.snapshot);
    n.source_revision = s.revision();
    n.source_fingerprint = s.fingerprint();
    let e = i.evidence.as_mut().unwrap();
    e.settings = s.clone();
    let n = Arc::make_mut(&mut e.snapshot);
    n.source_revision = s.revision();
    n.source_fingerprint = s.fingerprint();
    f.1.settings = s.clone();
    let at = samples::NOW;
    let mut study = LiveProcedureStudy::new(
        FrozenStudyProtocol::live_clock(s.clone(), at, 16 * 1024 * 1024).unwrap(),
    )
    .unwrap();
    let x = samples::sample(&f, at, 10000., 100, 0.);
    study.observe(x.0, &x.1, None, || at).unwrap();
    let root = std::env::temp_dir().join(format!("unicorm-622-export-{}", std::process::id()));
    let mut sink = sink::StudySink::new(&root, 14 * 1024 * 1024).unwrap();
    let mut export = Exporter::new();
    export.delta(&mut sink, &study).unwrap();
    let before = sink.requested_disk_bytes();
    export.delta(&mut sink, &study).unwrap();
    assert_eq!(before, sink.requested_disk_bytes());
    let text = std::fs::read_to_string(root.join("origins.jsonl")).unwrap();
    let row: Value = serde_json::from_str(text.lines().next().unwrap()).unwrap();
    assert_eq!(row["origin_us"], at);
    assert_eq!(row["features"].as_array().unwrap().len(), 6);
    assert_eq!(row["provenance"].as_array().unwrap().len(), 3);
    assert_eq!(row["origin"]["sequence"], 100);
    assert_eq!(row["input_reasons"][4], "None");
    let status = Exporter::status(&study, at, 1, 100, before);
    assert_eq!(status["predictive_admission"], false);
    assert_eq!(status["settings_fingerprint"], s.fingerprint());
    assert!(
        before * 4096 < 14 * 1024 * 1024,
        "compact maximum-row projection must fit requested disk reserve"
    );
    std::fs::remove_dir_all(root).unwrap();
}
