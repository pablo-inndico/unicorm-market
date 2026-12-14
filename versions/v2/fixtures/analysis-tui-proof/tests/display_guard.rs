use analysis_tui_proof::analysis_display::*;
use v2_analysis_contracts::{InputReason, analysis_channel::*};
#[test]
fn attachment_transport_lease_never_refreshes_expiry_or_reconstructs_settings() {
    let mut v =
        AnalysisAssessmentView::unavailable("UNAVAILABLE", InputReason::MissingInput, 7, 42);
    let context = DisplayContext {
        applied_revision: Some(3),
        applied_fingerprint: Some(9),
        source_generation: 7,
        response_assessed_at_us: 1000,
        request_age_us: 0,
    };
    assert!(display_guard(&v, Some(3), Some(9), &context).is_ok());
    let mut wrong = context.clone();
    wrong.applied_fingerprint = Some(10);
    assert!(display_guard(&v, Some(3), Some(9), &wrong).is_err());
    wrong = context.clone();
    wrong.source_generation = 8;
    assert!(display_guard(&v, Some(3), Some(9), &wrong).is_err());
    // The complete external view remains unchanged on failed receipt/identity checks.
    assert!(v.explanation.is_none());
    v.sequence = 43;
    assert_eq!(display_guard(&v, Some(3), Some(9), &context), Ok(()));
}

#[path = "../../../crates/market-analysis/tests/explanation_common/mod.rs"]
mod explanation_common;
#[test]
fn attachment_expired_numerical_publication_is_hidden_without_renewing_it() {
    let f = explanation_common::fixture();
    let e = v2_analysis_contracts::operator_explanation::project_explanation(
        &explanation_common::explain(&f),
    )
    .unwrap();
    let expiry = e.expires_at_us.unwrap();
    let at = e.assessed_at_us;
    let mut v = AnalysisAssessmentView::unavailable("ADVISORY", InputReason::None, 7, 42);
    v.explanation = Some(e);
    let mut c = DisplayContext {
        applied_revision: Some(3),
        applied_fingerprint: Some(9),
        source_generation: 7,
        response_assessed_at_us: at,
        request_age_us: 0,
    };
    assert!(display_guard(&v, Some(3), Some(9), &c).is_ok());
    c.request_age_us = expiry - at + 1;
    assert_eq!(
        display_guard(&v, Some(3), Some(9), &c),
        Err("Display expired; refresh pending")
    );
    assert_eq!(v.explanation.as_ref().unwrap().expires_at_us, Some(expiry));
}
