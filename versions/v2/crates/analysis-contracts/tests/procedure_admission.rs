use v2_analysis_contracts::*;
use v2_runtime_core::*;
fn settings() -> SharedSettingsSnapshot {
    SettingsPort::new()
        .restore(&FileSettingsRepository::new(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../audits/evidence/live-validation-pilot-2026-12-04/settings.snapshot"
        )))
        .unwrap()
        .unwrap()
}
fn manifest(s: &SharedSettingsSnapshot) -> ModelManifest {
    let identity = ModelIdentity {
        kind: BaselineModel::C1,
        version: "adaptive-ridge-v1-1-C1".into(),
        features: FeatureSchema::c1(),
        instrument: "BTCUSDT".into(),
        venue: s.candidate().venue,
        market_type: s.candidate().market_type,
        horizon_us: 600_000_000,
    };
    ModelManifest {
        schema_version: 1,
        identity: identity.clone(),
        fit_through_us: 110,
        calibration_through_us: 120,
        admission: Some(AdmissionIdentity {
            report_id: format!("procedure:{LIVE_STUDY_VERSION}:{}", "a".repeat(64)),
            model: identity,
            evaluated_through_us: 100,
            disposition: StudyDisposition::ProcedureAccepted,
        }),
    }
}
#[test]
fn later_procedure_instances_are_not_claimed_as_individually_held_out_static_models() {
    let s = settings();
    let mut m = manifest(&s);
    m.validate(&s, 200).unwrap();
    m.admission.as_mut().unwrap().disposition = StudyDisposition::Accepted;
    assert_eq!(m.validate(&s, 200), Err(InputReason::FutureInput));
}
#[test]
fn external_artifact_requests_cannot_inject_procedure_authority() {
    let s = settings();
    let m = manifest(&s);
    let request = ArtifactLoadRequest {
        settings: s,
        expected: m.identity,
        content_digest: ArtifactDigest([0; 32]),
        admission: m.admission,
        as_of_us: 200,
        session_state: SessionState::Closed,
        available_bytes: ANALYSIS_TOTAL_BYTES,
    };
    assert!(request.validate_boundary().is_err());
}
