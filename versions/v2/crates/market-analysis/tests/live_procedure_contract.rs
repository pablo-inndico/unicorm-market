use std::sync::Arc;
use v2_analysis_contracts::*;
use v2_market_analysis::*;
use v2_runtime_core::*;
fn protocol() -> Arc<FrozenStudyProtocol> {
    let s = SettingsPort::new()
        .restore(&FileSettingsRepository::new(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../audits/evidence/live-validation-pilot-2026-12-04/settings.snapshot"
        )))
        .unwrap()
        .unwrap();
    FrozenStudyProtocol::live_clock(s, 10_000_000_000, 16 * 1024 * 1024).unwrap()
}
#[test]
fn absent_bootstrap_stops_once_without_admission_or_multi_day_retry() {
    let p = protocol();
    let mut s = LiveProcedureStudy::new(p.clone()).unwrap();
    assert!(Arc::ptr_eq(s.settings(), p.settings()));
    assert!(s.requested_bytes().unwrap() <= 16 * 1024 * 1024);
    s.advance(p.timeline().calibration.end_us).unwrap();
    assert_eq!(s.state(), LiveStudyState::Inconclusive);
    assert!(s.qualification().is_none());
    assert!(s.advance(p.timeline().test.end_us + 1).is_err());
}
#[test]
fn a_missed_seal_gap_never_fits_after_test_has_started() {
    let p = protocol();
    let mut s = LiveProcedureStudy::new(p.clone()).unwrap();
    s.advance(p.timeline().test.start_us + 1).unwrap();
    assert_eq!(s.state(), LiveStudyState::Inconclusive);
    assert!(s.qualification().is_none());
    assert!(s.inner().models().is_empty());
}
#[test]
fn pending_attempt_cannot_mint_predictive_authority() {
    let s = LiveProcedureStudy::new(protocol()).unwrap();
    assert_eq!(s.state(), LiveStudyState::Bootstrap);
    assert!(s.qualification().is_none());
}
#[test]
fn live_paired_uncertainty_does_not_bridge_a_missing_slot_or_generation() {
    let mut pairs = Vec::new();
    for block in 0..3 {
        for n in 0..10 {
            pairs.push(LivePairedScore {
                scheduled_us: (block * 100 + n) as u64,
                epochs: [Some(([1; 32], 1)); 3],
                block,
                improvement_bps: 1.,
                covered: true,
            });
        }
    }
    assert!(live_paired_intervals(&pairs, 1).unwrap().is_some());
    pairs[5].epochs[0] = Some(([1; 32], 2));
    assert!(live_paired_intervals(&pairs, 1).unwrap().is_none());
}
