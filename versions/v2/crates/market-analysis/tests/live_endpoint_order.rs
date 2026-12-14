mod study_common;
use std::sync::Arc;
use study_common::*;
use v2_analysis_contracts::*;
use v2_market_analysis::*;
use v2_runtime_core::*;
#[test]
fn the_actual_deadline_endpoint_is_observed_before_inclusive_maturation() {
    let mut f = fixture();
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
    let p = FrozenStudyProtocol::live_clock(s, NOW, 16 * 1024 * 1024).unwrap();
    let mut study = LiveProcedureStudy::new(p).unwrap();
    let x = sample(&f, NOW, 10000., 100, 0.);
    study.observe(x.0, &x.1, None, || NOW).unwrap();
    let deadline = NOW + 600_000_000;
    let before = sample(&f, deadline - 5_000_000, 10000., 101, 0.);
    study
        .observe(before.0, &before.1, None, || deadline - 5_000_000)
        .unwrap();
    let actual = sample(&f, deadline, 10010., 102, 0.);
    study
        .observe(actual.0, &actual.1, None, || deadline)
        .unwrap();
    let row = &study.inner().timeline().rows()[0];
    assert_eq!(row.endpoint.unwrap().observed_at_us, deadline);
    assert!(matches!(row.state,EvaluationLabelState::Matured(y) if (y.return_bps-10.).abs()<1e-8));
}
