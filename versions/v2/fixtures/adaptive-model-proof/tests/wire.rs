mod common;
use common::*;
use v2_analysis_contracts::{analysis_channel::*, operator_adaptive::*, *};
#[test]
fn optional_lifecycle_uses_the_existing_envelope_and_rejects_mixed_settings() {
    let s = settings();
    let mut life = ModelLifecycle::new(s.clone(), 10);
    life.recorded = 2;
    life.pending = 2;
    let mut a = AnalysisAssessmentView::unavailable("WARMING", InputReason::Warming, 0, 0);
    let mut view = AdaptiveView::new(Some(&s), s.candidate().adaptive_model, false);
    view.lifecycle = Some(LifecycleView::from(&life));
    a.metrics = Some(AnalysisMetricsView {
        readiness: "NO_SAMPLES".into(),
        learning: Some(view),
        ..Default::default()
    });
    let mut e = AnalysisEnvelope {
        schema_version: 1,
        measurement_schema_version: v2_runtime_core::INTERNAL_MEASUREMENT_SCHEMA_VERSION,
        assessed_at_us: 11,
        settings_revision: Some(s.revision()),
        settings_fingerprint: Some(s.fingerprint()),
        sections: AnalysisSections {
            book: None,
            assessment: Some(a),
        },
    };
    let encoded = encode_analysis(&e).unwrap();
    assert!(encoded.starts_with("ANALYSIS1|"));
    assert_eq!(decode_analysis(&encoded).unwrap(), e);
    let mut old: serde_json::Value =
        serde_json::from_str(encoded.strip_prefix("ANALYSIS1|").unwrap()).unwrap();
    old["sections"]["assessment"]["metrics"]
        .as_object_mut()
        .unwrap()
        .remove("learning");
    assert!(decode_analysis(&format!("ANALYSIS1|{old}")).is_ok());
    e.settings_revision = Some(s.revision() + 1);
    assert!(encode_analysis(&e).is_err());
}
#[test]
fn typed_edits_require_a_closed_session_and_keep_canonical_units() {
    let p = v2_runtime_core::AdaptiveModelPolicy::default();
    for edit in [
        AdaptiveEdit::Toggle,
        AdaptiveEdit::Cadence,
        AdaptiveEdit::Retention,
        AdaptiveEdit::Pairs,
    ] {
        assert!(edit.prepare(p, true).is_err());
        let next = edit.prepare(p, false).unwrap();
        assert!(next.valid());
        assert_ne!(p, next);
        let wire = encode_adaptive_edit(edit).unwrap();
        assert_eq!(
            decode_analysis_edit(&wire).unwrap(),
            AnalysisEdit::Adaptive(edit)
        );
        assert!(v2_analysis_contracts::operator_book::decode_book_edit(&wire).is_err());
    }
    assert_eq!(
        AdaptiveEdit::Cadence
            .prepare(p, false)
            .unwrap()
            .update_interval_us,
        3_600_000_000
    );
}
