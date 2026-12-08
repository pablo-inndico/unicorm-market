//! A live endpoint observed a few milliseconds after the deadline is the
//! horizon reference, not a reason to fall back to the previous publication.
mod forward_common;
use forward_common::*;
use v2_analysis_contracts::*;
use v2_market_analysis::*;

fn cadence(f: &Fixture) -> u64 {
    f.1.settings.operation_profile().policy.decision_cadence_us
}

/// Origin at NOW; the previous publication lands `before` µs ahead of the
/// deadline and the horizon publication `after` µs past it.
fn race(grace: u64, before: u64, after: u64) -> (EvaluationLabelState, u64) {
    let f = fixture();
    let h = f.1.settings.candidate().operation_horizon_us;
    let c = cadence(&f);
    let mut e = ForwardEvaluator::new(plan(&f, 8))
        .unwrap()
        .with_endpoint_grace(grace);
    observe(&mut e, sample(&f, NOW, 10000., 20));
    let id = e.register_origin(None).unwrap();
    observe(&mut e, sample(&f, NOW + h - before, 10010., 21));
    observe(&mut e, sample(&f, NOW + h + after, 10020., 22));
    e.advance(NOW + h + c).unwrap();
    let row = &e.rows()[id];
    (
        row.state,
        row.endpoint.map_or(0, |p| p.midpoint as u64),
    )
}

#[test]
fn without_grace_a_late_horizon_reference_loses_the_race_to_a_stale_one() {
    let f = fixture();
    let c = cadence(&f);
    let (state, _) = race(0, c + 1, 1);
    assert_eq!(
        state,
        EvaluationLabelState::Excluded(EvaluationExclusion::StaleEndpoint)
    );
}

#[test]
fn a_horizon_reference_inside_half_a_cadence_matures_the_label() {
    let f = fixture();
    let c = cadence(&f);
    let (state, endpoint) = race(c / 2, c + 1, 1);
    let EvaluationLabelState::Matured(y) = state else {
        panic!("expected a matured label, got {state:?}");
    };
    assert_eq!(endpoint, 10020);
    close(y.return_bps, 20.);
    assert_eq!(y.endpoint_age_us, 1);
}

#[test]
fn a_reference_beyond_the_grace_never_becomes_the_endpoint() {
    let f = fixture();
    let c = cadence(&f);
    let (state, endpoint) = race(c / 2, c, c / 2 + 1);
    let EvaluationLabelState::Matured(y) = state else {
        panic!("expected a matured label, got {state:?}");
    };
    assert_eq!(endpoint, 10010);
    close(y.return_bps, 10.);
    assert_eq!(y.endpoint_age_us, c);
}

#[test]
fn a_label_is_not_final_until_its_grace_has_passed() {
    let f = fixture();
    let h = f.1.settings.candidate().operation_horizon_us;
    let c = cadence(&f);
    let mut e = ForwardEvaluator::new(plan(&f, 8))
        .unwrap()
        .with_endpoint_grace(c / 2);
    observe(&mut e, sample(&f, NOW, 10000., 20));
    let id = e.register_origin(None).unwrap();
    e.advance(NOW + h).unwrap();
    assert_eq!(
        e.label(id, EvaluationPhase::Fit),
        Err(EvaluationError::NotMature)
    );
    e.advance(NOW + h + c / 2 + 1).unwrap();
    assert!(e.label(id, EvaluationPhase::Fit).is_err());
    assert_ne!(e.rows()[id].state, EvaluationLabelState::Pending);
}
