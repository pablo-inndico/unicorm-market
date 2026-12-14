mod payoff_common;
use payoff_common::{inputs, request, terminal};
use std::{sync::Arc, time::Instant};
use v2_analysis_contracts::*;
use v2_runtime_core::{MeasurementUnit, SettingsCandidate, SettingsPort};
#[test]
fn intent_shares_exact_input_request_settings_and_borrows_native_reference() {
    let (input, c) = inputs::fixture();
    let r = request(input.clone());
    let intent = BarrierIntent::from_request(r.clone(), &c).unwrap();
    assert!(Arc::ptr_eq(intent.request(), &r));
    assert!(Arc::ptr_eq(&intent.request().input, &input));
    assert!(Arc::ptr_eq(intent.settings(), &c.settings));
    assert_eq!(intent.origin_at_us(), input.assessed_at_us);
    assert_eq!(
        intent.deadline_at_us(),
        input.assessed_at_us + c.settings.candidate().operation_horizon_us
    );
    assert_eq!(intent.expires_at_us(), inputs::NOW + 1000);
    assert_eq!(intent.origin_midpoint(), 10000.);
    assert!(Arc::ptr_eq(
        intent.reference_source(),
        input.context.as_ref().unwrap().source.as_ref().unwrap()
    ));
    assert_eq!(intent.distance_unit(), MeasurementUnit::BasisPoints);
    intent.validate(&r, &c).unwrap();
    assert_eq!(
        c.settings.operation_profile().target_authority.as_str(),
        "UNAVAILABLE"
    );
}
#[test]
fn invalid_geometry_versions_horizon_and_positive_price_constraints_reject() {
    let (input, c) = inputs::fixture();
    let base = request(input);
    for (target, stop, side) in [
        (0., 10., BarrierSide::Long),
        (20., -1., BarrierSide::Long),
        (f64::NAN, 10., BarrierSide::Long),
        (20., f64::INFINITY, BarrierSide::Long),
        (20., 10000., BarrierSide::Long),
        (10000., 10., BarrierSide::Short),
    ] {
        let mut r = (*base).clone();
        r.target_distance_bps = target;
        r.stop_distance_bps = stop;
        r.side = side;
        assert!(BarrierIntent::from_request(Arc::new(r), &c).is_err());
    }
    let mut r = (*base).clone();
    r.schema_version = 2;
    assert_eq!(
        BarrierIntent::from_request(Arc::new(r), &c).unwrap_err(),
        InputReason::UnsupportedSchema
    );
    let mut r = (*base).clone();
    r.policy_version = "different-policy".into();
    assert_eq!(
        BarrierIntent::from_request(Arc::new(r), &c).unwrap_err(),
        InputReason::WrongDefinition
    );
    let mut r = (*base).clone();
    r.horizon = ForecastHorizon::NextTick;
    assert_eq!(
        BarrierIntent::from_request(Arc::new(r), &c).unwrap_err(),
        InputReason::WrongHorizon
    );
}
#[test]
fn full_settings_and_original_request_identity_cannot_be_replaced_by_equal_copies() {
    let (input, mut c) = inputs::fixture();
    let r = request(input);
    let i = BarrierIntent::from_request(r.clone(), &c).unwrap();
    let copy = Arc::new((*r).clone());
    assert_eq!(i.validate(&copy, &c), Err(InputReason::MissingProvenance));
    c.settings = Arc::new((*c.settings).clone());
    assert_eq!(i.validate(&r, &c), Err(InputReason::ForeignSettings));
}
#[test]
fn reference_generation_sequence_validity_clock_and_expiry_are_rechecked() {
    let (input, c) = inputs::fixture();
    let r = request(input);
    let i = BarrierIntent::from_request(r.clone(), &c).unwrap();
    let mut changed = c.clone();
    changed.sources[0].generation += 1;
    assert_eq!(
        i.validate(&r, &changed),
        Err(InputReason::GenerationChanged)
    );
    changed = c.clone();
    changed.sources[0].sequence += 1;
    assert_eq!(i.validate(&r, &changed), Err(InputReason::OutOfOrder));
    changed = c.clone();
    changed.sources[0].valid = false;
    assert_eq!(i.validate(&r, &changed), Err(InputReason::WrongSource));
    changed = c.clone();
    changed.as_of_us += 1001;
    assert_eq!(i.validate(&r, &changed), Err(InputReason::Stale));
    changed = c.clone();
    changed.as_of_us -= 1;
    assert_eq!(i.validate(&r, &changed), Err(InputReason::FutureInput));
}
#[test]
fn deadline_is_not_renewed_and_expiry_cannot_outlive_source_or_deadline() {
    let (input, mut c) = inputs::fixture();
    let r = request(input);
    c.as_of_us += 500;
    let i = BarrierIntent::from_request(r.clone(), &c).unwrap();
    assert_eq!(i.deadline_at_us(), inputs::NOW + 600_000_000);
    assert_eq!(i.expires_at_us(), inputs::NOW + 1000);
    let mut bad = (*r).clone();
    bad.expires_at_us = inputs::NOW + c.settings.candidate().stale_after_us + 1;
    assert_eq!(
        BarrierIntent::from_request(Arc::new(bad), &c).unwrap_err(),
        InputReason::Stale
    );
}
#[test]
fn valid_terminal_quantiles_cannot_supply_path_payoff_or_cost_authority() {
    let (o, m, v, c) = terminal();
    assert!(o.estimate().is_some());
    let r = request(v.selection.input.clone());
    let i = Arc::new(BarrierIntent::from_request(r, &c).unwrap());
    let before = Arc::strong_count(&o);
    let p = PayoffAuthoritySnapshot::assess(Some(&i), Some(&o), Some(&m), Some(&v), &c).unwrap();
    assert_eq!(p.state(), AnalysisState::Unavailable);
    assert!(Arc::ptr_eq(p.settings(), &c.settings));
    assert!(Arc::ptr_eq(p.intent().unwrap(), &i));
    assert_eq!(Arc::strong_count(&o), before);
    assert_eq!(p.gates().path, PayoffBlocker::TerminalRangeOnly);
    assert_eq!(p.gates().payoff, PayoffBlocker::MissingExecutablePayoff);
    assert_eq!(p.gates().costs, PayoffBlocker::MissingExecutionCosts);
}
#[test]
fn missing_barriers_path_and_costs_remain_independent_even_with_configured_fees() {
    let (input, c) = inputs::fixture();
    assert!(c.settings.candidate().entry_fee_bps > 0.);
    let empty = PayoffAuthoritySnapshot::assess(None, None, None, None, &c).unwrap();
    assert_eq!(empty.gates().path, PayoffBlocker::MissingBarrierIntent);
    assert_eq!(empty.gates().costs, PayoffBlocker::MissingExecutionCosts);
    let i = Arc::new(BarrierIntent::from_request(request(input), &c).unwrap());
    let p = PayoffAuthoritySnapshot::assess(Some(&i), None, None, None, &c).unwrap();
    assert_eq!(p.gates().path, PayoffBlocker::MissingPathAuthority);
    assert_eq!(p.gates().payoff, empty.gates().payoff);
}
#[test]
fn wrong_terminal_bundle_is_rejected_and_unadmitted_terminal_stays_explicit() {
    let (o, m, v, c) = terminal();
    let i = Arc::new(BarrierIntent::from_request(request(v.selection.input.clone()), &c).unwrap());
    let foreign = Arc::new((*v).clone());
    assert!(
        PayoffAuthoritySnapshot::assess(Some(&i), Some(&o), Some(&m), Some(&foreign), &c).is_err()
    );
    let u = Arc::new(OpportunitySnapshot::unavailable(&c, InputReason::NotAdmitted).unwrap());
    let p = PayoffAuthoritySnapshot::assess(Some(&i), Some(&u), None, None, &c).unwrap();
    assert_eq!(p.terminal_reason(), Some(InputReason::NotAdmitted));
    assert_eq!(p.gates().path, PayoffBlocker::MissingPathAuthority);
}
#[test]
fn unavailable_report_is_bounded_and_reuse_requires_same_original_intent() {
    let (input, mut c) = inputs::fixture();
    let i = Arc::new(BarrierIntent::from_request(request(input), &c).unwrap());
    let p = PayoffAuthoritySnapshot::assess(Some(&i), None, None, None, &c).unwrap();
    p.validate(Some(&i), &c).unwrap();
    let copy = Arc::new((*i).clone());
    assert_eq!(
        p.validate(Some(&copy), &c),
        Err(InputReason::MissingProvenance)
    );
    c.available_bytes = 1;
    assert_eq!(
        PayoffAuthoritySnapshot::assess(None, None, None, None, &c).unwrap_err(),
        InputReason::Capacity
    );
    assert_eq!(p.validate(Some(&i), &c), Err(InputReason::Capacity));
}
#[test]
fn new_contract_only_cohort_retains_no_turn_history_or_terminal_lease() {
    let (o, m, v, c) = terminal();
    let i = Arc::new(BarrierIntent::from_request(request(v.selection.input.clone()), &c).unwrap());
    let input_refs = Arc::strong_count(&v.selection.input);
    let range_refs = Arc::strong_count(&o);
    let start = Instant::now();
    let mut d = v2_runtime_core::LatencyWindow::new(128);
    let mut bytes = 0;
    for _ in 0..128 {
        let t = Instant::now();
        let p =
            PayoffAuthoritySnapshot::assess(Some(&i), Some(&o), Some(&m), Some(&v), &c).unwrap();
        p.validate(Some(&i), &c).unwrap();
        bytes = bytes.max(p.requested_bytes());
        d.observe(t.elapsed().as_micros() as u64);
    }
    assert_eq!(Arc::strong_count(&v.selection.input), input_refs);
    assert_eq!(Arc::strong_count(&o), range_refs);
    assert!(bytes <= ANALYSIS_TOTAL_BYTES);
    assert!(start.elapsed().as_secs() < 20);
    let q = d.distribution();
    eprintln!(
        "PAYOFF_COHORT turns=128 p50_us={} p95_us={} p99_us={} max_us={} wall_us={} requested_bytes={}",
        q.p50_us.unwrap(),
        q.p95_us.unwrap(),
        q.p99_us.unwrap(),
        q.max_us.unwrap(),
        start.elapsed().as_micros(),
        bytes
    );
    // Existing full settings, not a reduced module policy or a new fee conversion.
    let s = SettingsPort::new()
        .apply(SettingsCandidate::minimal("BTCUSDT"))
        .unwrap();
    assert_eq!(
        s.candidate().operation_horizon_us,
        c.settings.candidate().operation_horizon_us
    );
}
