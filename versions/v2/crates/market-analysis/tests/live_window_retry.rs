//! Deferring publication contention is allowed only inside the original deadline.
mod study_common;
use std::sync::Arc;
use study_common::*;
use v2_analysis_contracts::*;
use v2_market_analysis::*;
use v2_runtime_core::*;
fn live() -> (Fixture, LiveProcedureStudy) {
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
    let study =
        LiveProcedureStudy::new(FrozenStudyProtocol::live_clock(s, NOW, 16 * 1024 * 1024).unwrap())
            .unwrap();
    (f, study)
}
#[test]
fn live_transient_read_can_complete_within_original_lateness_but_cannot_renew_it() {
    let (f, mut study) = live();
    study
        .unavailable_input(NOW, InputReason::OutOfOrder)
        .unwrap();
    assert!(
        study.slot_audit().is_empty(),
        "a transient first read cannot waste the entire500ms allowance"
    );
    let x = sample(&f, NOW + 100_000, 10000., 100, 0.);
    study.observe(x.0, &x.1, None, || NOW + 100_000).unwrap();
    assert_eq!(study.slot_audit()[0].native_origin_us, Some(NOW + 100_000));
    assert_eq!(study.slot_audit()[0].scheduled_us, NOW);
    assert_eq!(study.inner().recorded(), 1);
    study
        .unavailable_input(NOW + 5_000_000, InputReason::Capacity)
        .unwrap();
    study
        .unavailable_input(NOW + 5_500_001, InputReason::Capacity)
        .unwrap();
    let a = &study.slot_audit()[1];
    assert_eq!(a.number, 1);
    assert_eq!(a.reason, InputReason::Capacity);
    assert_eq!(a.native_origin_us, None);
    assert_eq!(a.attempted_at_us, Some(NOW + 5_000_000));
    let late = sample(&f, NOW + 5_500_002, 10001., 101, 0.);
    study
        .observe(late.0, &late.1, None, || NOW + 5_500_002)
        .unwrap();
    assert_eq!(study.inner().recorded(), 1);
    assert_eq!(study.slot_audit().len(), 2);
}
#[test]
fn live_quality_rejection_is_not_retried_for_a_more_favourable_feature() {
    let (_, mut study) = live();
    study
        .unavailable_input(NOW, InputReason::SourceLimited)
        .unwrap();
    assert_eq!(study.slot_audit()[0].reason, InputReason::SourceLimited);
    assert_eq!(study.slot_audit()[0].native_origin_us, None);
}
#[test]
fn live_regressed_reference_is_not_rescued_by_a_later_frame_inside_the_allowance() {
    let (f, mut study) = live();
    let first = sample(&f, NOW, 10000., 100, 0.);
    study.observe(first.0, &first.1, None, || NOW).unwrap();
    let at = NOW + 5_000_000;
    let reversed = sample(&f, at, 10000., 99, 0.);
    assert!(study.observe(reversed.0, &reversed.1, None, || at).is_err());
    let recovery = sample(&f, at + 100_000, 10001., 101, 0.);
    study
        .observe(recovery.0, &recovery.1, None, || at + 100_000)
        .unwrap();
    let failed = &study.slot_audit()[1];
    assert_eq!(failed.reason, InputReason::OutOfOrder);
    assert_eq!(failed.native_origin_us, None);
    assert_eq!(failed.attempted_at_us, Some(at));
    assert_eq!(study.inner().recorded(), 1);
}
