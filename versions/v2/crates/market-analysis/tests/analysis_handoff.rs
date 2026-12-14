mod handoff_common;
use handoff_common::*;
use std::sync::Arc;
use std::time::Instant;
use v2_analysis_contracts::*;
use v2_market_analysis::*;
fn prepare(f: &Fixture) -> Result<Arc<AnalysisHandoffSnapshot>, InputReason> {
    prepare_analysis_handoff(
        f.request.clone(),
        f.manifest.as_ref(),
        f.vector.as_ref(),
        &f.context,
    )
}
#[test]
fn favorable_thesis_with_missing_economics_never_grants_entry_or_risk_approval() {
    let f = missing_economics();
    assert_eq!(
        f.request.source.thesis.agreement,
        ThesisAgreement::BidHeavyWithBuys
    );
    let h = prepare(&f).unwrap();
    assert_eq!(h.entry_authority(), HandoffEntryAuthority::NotGranted);
    assert_eq!(
        h.risk_authority(),
        HandoffRiskAuthority::RequiresIndependentAssessment
    );
    assert_eq!(
        non_entry_requirement(NetEconomicsLimitation::Unavailable),
        NonEntryRequirement::WatchOrNoTrade
    );
    assert!(Arc::ptr_eq(h.source(), &f.request.source));
    assert!(Arc::ptr_eq(h.payoff(), &f.request.payoff));
    assert_eq!(
        h.payoff().gates().costs,
        PayoffBlocker::MissingExecutionCosts
    );
}
#[test]
fn positive_terminal_and_insufficient_net_economics_require_no_trade_without_erasing_forecast() {
    let f = positive_terminal();
    let estimate = *f.request.source.opportunity.estimate().unwrap();
    assert!(estimate.q50_bps > 0.);
    let h = prepare(&f).unwrap();
    assert_eq!(
        non_entry_requirement(NetEconomicsLimitation::Insufficient),
        NonEntryRequirement::NoTrade
    );
    assert_eq!(h.source().opportunity.estimate(), Some(&estimate));
    assert_eq!(h.entry_authority(), HandoffEntryAuthority::NotGranted);
    assert!(Arc::ptr_eq(&h.source().input, &f.request.source.input));
    assert!(Arc::ptr_eq(h.settings(), &f.context.settings));
}
#[test]
fn future_economics_and_risk_read_one_trait_object_and_the_same_full_settings() {
    let f = missing_economics();
    let h: Arc<dyn AnalysisHandoffPort> = prepare(&f).unwrap();
    let economics = h.clone();
    let risk = h.clone();
    assert!(Arc::ptr_eq(&economics, &risk));
    assert!(Arc::ptr_eq(economics.settings(), risk.settings()));
    assert!(Arc::ptr_eq(economics.request(), &f.request));
    assert_eq!(risk.schema_version(), 1);
    assert_eq!(risk.policy_version(), ANALYSIS_HANDOFF_POLICY_VERSION);
    risk.validate(&f.request, None, None, &f.context).unwrap();
}
#[test]
fn copied_request_and_equal_settings_cannot_replace_original_authority() {
    let f = missing_economics();
    let h = prepare(&f).unwrap();
    let copy = Arc::new((*f.request).clone());
    assert_eq!(
        h.validate(&copy, None, None, &f.context),
        Err(InputReason::MissingProvenance)
    );
    let mut c = f.context.clone();
    c.settings = Arc::new((*c.settings).clone());
    assert_eq!(
        h.validate(&f.request, None, None, &c),
        Err(InputReason::ForeignSettings)
    );
}
#[test]
fn build_and_reuse_reject_current_source_generation_sequence_and_validity_changes() {
    let f = missing_economics();
    let h = prepare(&f).unwrap();
    for which in 0..3 {
        let mut c = f.context.clone();
        if which == 0 {
            c.sources[0].generation += 1;
        } else if which == 1 {
            c.sources[0].sequence += 1;
        } else {
            c.sources[0].valid = false;
        }
        let built = prepare_analysis_handoff(f.request.clone(), None, None, &c).unwrap_err();
        let cached = h.validate(&f.request, None, None, &c).unwrap_err();
        assert_eq!(built, cached);
    }
}
#[test]
fn mixed_section_and_input_arcs_are_not_repaired_or_relabelled() {
    let f = missing_economics();
    let mut r = (*f.request).clone();
    let s = Arc::make_mut(&mut r.source);
    s.thesis = Arc::new((*s.thesis).clone());
    assert_eq!(
        prepare_analysis_handoff(Arc::new(r), None, None, &f.context).unwrap_err(),
        InputReason::MissingProvenance
    );
    let mut r = (*f.request).clone();
    let s = Arc::make_mut(&mut r.source);
    s.input = Arc::new((*s.input).clone());
    assert_eq!(
        prepare_analysis_handoff(Arc::new(r), None, None, &f.context).unwrap_err(),
        InputReason::MissingProvenance
    );
}
#[test]
fn time_cannot_reverse_or_renew_original_expiry_and_horizon() {
    let f = missing_economics();
    let h = prepare(&f).unwrap();
    let expiry = f.request.source.explanation.expires_at_us.unwrap();
    assert_eq!(h.expires_at_us(), Some(expiry));
    let mut c = f.context.clone();
    c.as_of_us = expiry + 1;
    assert_eq!(
        h.validate(&f.request, None, None, &c),
        Err(InputReason::Stale)
    );
    c = f.context.clone();
    c.as_of_us -= 1;
    assert_eq!(
        h.validate(&f.request, None, None, &c),
        Err(InputReason::FutureInput)
    );
    let mut r = (*f.request).clone();
    Arc::make_mut(&mut r.source).assessed_at_us = f.context.as_of_us + 1;
    assert_eq!(
        prepare_analysis_handoff(Arc::new(r), None, None, &f.context).unwrap_err(),
        InputReason::FutureInput
    );
}
#[test]
fn schema_capacity_and_forged_public_ownership_counters_fail_closed() {
    let f = missing_economics();
    let mut r = (*f.request).clone();
    r.schema_version = 2;
    assert_eq!(
        prepare_analysis_handoff(Arc::new(r), None, None, &f.context).unwrap_err(),
        InputReason::UnsupportedSchema
    );
    let mut c = f.context.clone();
    c.available_bytes = 1;
    assert_eq!(
        prepare_analysis_handoff(f.request.clone(), None, None, &c).unwrap_err(),
        InputReason::Capacity
    );
    let mut r = (*f.request).clone();
    Arc::make_mut(&mut r.source).requested_bytes = 0;
    assert_eq!(
        prepare_analysis_handoff(Arc::new(r), None, None, &f.context).unwrap_err(),
        InputReason::WrongDefinition
    );
}
#[test]
fn mismatched_original_forecast_vector_and_model_are_not_new_risk_authority() {
    let f = positive_terminal();
    let other = Arc::new((**f.vector.as_ref().unwrap()).clone());
    assert_eq!(
        prepare_analysis_handoff(
            f.request.clone(),
            f.manifest.as_ref(),
            Some(&other),
            &f.context
        )
        .unwrap_err(),
        InputReason::MissingProvenance
    );
    assert!(
        prepare_analysis_handoff(f.request.clone(), None, f.vector.as_ref(), &f.context).is_err()
    );
}
#[test]
fn only_the_new_delivery_boundary_is_measured_without_retaining_turn_history() {
    let f = missing_economics();
    let n = Arc::strong_count(&f.request.source);
    let input_n = Arc::strong_count(&f.request.source.input);
    let mut latency = v2_runtime_core::LatencyWindow::new(128);
    let t = Instant::now();
    let mut bytes = 0;
    for _ in 0..128 {
        let start = Instant::now();
        let h = prepare(&f).unwrap();
        h.validate(&f.request, None, None, &f.context).unwrap();
        bytes = bytes.max(h.requested_bytes());
        latency.observe(start.elapsed().as_micros() as u64);
    }
    assert!(t.elapsed().as_secs() < 20);
    assert_eq!(Arc::strong_count(&f.request.source), n);
    assert_eq!(Arc::strong_count(&f.request.source.input), input_n);
    assert!(bytes <= ANALYSIS_TOTAL_BYTES);
    let d = latency.distribution();
    eprintln!(
        "HANDOFF_COHORT turns=128 p50_us={} p95_us={} p99_us={} max_us={} wall_us={} requested_bytes={}",
        d.p50_us.unwrap(),
        d.p95_us.unwrap(),
        d.p99_us.unwrap(),
        d.max_us.unwrap(),
        t.elapsed().as_micros(),
        bytes
    );
}
