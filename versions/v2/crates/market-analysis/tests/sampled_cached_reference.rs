//! NEW operational-refusal regressions; synthetic clocks, no market replay.
mod sampled_live_common;
use sampled_live_common::*;
use std::sync::Arc;
use v2_analysis_contracts::*;
use v2_market_analysis::*;
fn study() -> (
    (Arc<AnalysisInputView>, AnalysisReadContext),
    LiveProcedureStudy,
) {
    let f = live_fixture();
    let p = FrozenStudyProtocol::sampled_live_clock(f.1.settings.clone(), NOW, 16 * 1024 * 1024)
        .unwrap();
    let mut s = LiveProcedureStudy::new(p).unwrap();
    let x = sampled(&f, NOW, 10000., 22, 0.);
    s.observe(x.0, &x.1, None, || NOW).unwrap();
    (f, s)
}
fn at(
    mut x: (Arc<AnalysisInputView>, AnalysisReadContext),
    now: u64,
) -> (Arc<AnalysisInputView>, AnalysisReadContext) {
    x.1.as_of_us = now;
    Arc::make_mut(&mut x.0).assessed_at_us = now;
    x
}
#[test]
fn sampled_cached_expiry_defers_the_slot_without_suspending_the_price_series() {
    let (f, mut s) = study();
    let x = at(sampled(&f, NOW, 10000., 22, 0.), NOW + 5_000_000);
    assert!(
        s.capture_current(x.0, &x.1, None, || x.1.as_of_us).is_ok(),
        "the old expected-cadence reference must wait for a fresh publication"
    );
    assert_eq!(s.inner().recorded(), 1);
    assert_eq!(
        s.inner().timeline().rows()[0].state,
        EvaluationLabelState::Pending
    );
    let x = at(
        sampled(&f, NOW + 5_000_000, 10001., 23, 0.),
        NOW + 5_100_000,
    );
    s.observe(x.0, &x.1, None, || x.1.as_of_us).unwrap();
    assert_eq!(
        s.inner().recorded(),
        2,
        "the first fresh reference inside500ms must use the original slot"
    );
    assert_eq!(s.inner().timeline().rows()[1].origin_us, NOW + 5_100_000);
}
#[test]
fn sampled_unseen_pre_floor_reference_is_stale_and_cannot_restore_an_endpoint() {
    let f = live_fixture();
    let p = FrozenStudyProtocol::sampled_live_clock(f.1.settings.clone(), NOW, 16 * 1024 * 1024)
        .unwrap();
    let mut e = ForwardEvaluator::new(p.timeline().clone()).unwrap();
    let x = sampled(&f, NOW, 10000., 22, 0.);
    e.observe(x.0, &x.1).unwrap();
    e.register_origin(None).unwrap();
    e.suspend_reference(NOW + 5_000_001).unwrap();
    let x = at(
        sampled(&f, NOW + 5_000_000, 10001., 23, 0.),
        NOW + 5_000_002,
    );
    assert_eq!(
        e.register_current_origin(x.0, &x.1, None),
        Err(EvaluationError::Contract(InputReason::Stale))
    );
    assert_eq!(e.rows().len(), 1);
    assert!(e.rows()[0].endpoint.is_none());
    let end = NOW + 600_000_000;
    let x = sampled(&f, end - 50, 9990., 24, 0.);
    e.observe(x.0, &x.1).unwrap();
    e.advance(end).unwrap();
    assert!(matches!(
        e.rows()[0].state,
        EvaluationLabelState::Matured(_)
    ));
    assert_eq!(e.rows()[0].endpoint.unwrap().observed_at_us, end - 50);
}
#[test]
fn sampled_unseen_post_floor_reference_still_requires_its_exact_observation() {
    let f = live_fixture();
    let p = FrozenStudyProtocol::sampled_live_clock(f.1.settings.clone(), NOW, 16 * 1024 * 1024)
        .unwrap();
    let mut e = ForwardEvaluator::new(p.timeline().clone()).unwrap();
    let x = sampled(&f, NOW, 10000., 22, 0.);
    e.observe(x.0, &x.1).unwrap();
    e.register_origin(None).unwrap();
    let x = sampled(&f, NOW + 5_000_000, 10001., 23, 0.);
    assert_eq!(
        e.register_current_origin(x.0, &x.1, None),
        Err(EvaluationError::Contract(InputReason::MissingProvenance))
    );
    assert_eq!(e.rows().len(), 1);
}
#[test]
fn sampled_cached_wait_never_extends_a_slot_beyond_its_frozen_allowance() {
    let (f, mut s) = study();
    let x = at(sampled(&f, NOW, 10000., 22, 0.), NOW + 5_500_001);
    assert!(s.capture_current(x.0, &x.1, None, || x.1.as_of_us).is_ok());
    let x = sampled(&f, NOW + 5_600_000, 10001., 23, 0.);
    s.observe(x.0, &x.1, None, || x.1.as_of_us).unwrap();
    assert_eq!(s.inner().recorded(), 1);
    assert_eq!(s.missed_slots(), 1);
}
