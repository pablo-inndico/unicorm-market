//! New ownership/scope regressions for the additive sampled-price certificate.
#[path = "../../../fixtures/baseline-input.rs"]
mod fixture;
use std::sync::Arc;
use v2_analysis_contracts::*;
#[test]
fn c1_repair_sampled_proof_requires_exact_full_settings_and_context_arcs() {
    let (input, _) = fixture::fixture();
    let p = input.context.as_ref().unwrap();
    let proof = SampledContextProof {
        settings: input.settings.clone(),
        context: p.snapshot.clone(),
        series_epoch: 1,
        fast: SampledWindowProof::default(),
        slow: SampledWindowProof::default(),
        raw_transitions: 0,
        raw_gaps: 0,
        unknown_transitions: 0,
        missing_publications: 0,
    };
    assert!(
        proof
            .validate_identity(&input.settings, &p.snapshot, 1)
            .is_ok()
    );
    let cloned = Arc::new((*p.snapshot).clone());
    assert_eq!(
        proof.validate_identity(&input.settings, &cloned, 1),
        Err(InputReason::MissingProvenance)
    );
    let foreign = v2_runtime_core::SettingsPort::new()
        .apply(input.settings.candidate().clone())
        .unwrap();
    assert_eq!(
        proof.validate_identity(&foreign, &p.snapshot, 1),
        Err(InputReason::ForeignSettings)
    );
    assert_eq!(
        proof.validate_identity(&input.settings, &p.snapshot, 2),
        Err(InputReason::GenerationChanged)
    );
}
#[test]
fn c1_repair_window_proof_never_certifies_an_unknown_oldest_return() {
    let (input, _) = fixture::fixture();
    let p = input.context.as_ref().unwrap();
    let w = SampledWindowProof {
        window_us: p.snapshot.fast.window_us,
        first_index: Some(781),
        last_index: Some(800),
        observations: 20,
        predecessor_index: Some(780),
        predecessor_known: false,
        contributions_observed: true,
    };
    assert_eq!(
        w.validate(&p.snapshot.fast, p.snapshot.cadence_us, 800),
        Err(InputReason::MissingProvenance)
    );
}
