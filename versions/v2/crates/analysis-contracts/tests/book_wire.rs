#![cfg(feature = "operator-wire")]
use v2_analysis_contracts::operator_book::*;
use v2_runtime_core::{SessionState, SettingsCandidate};
#[test]
fn optional_wire_is_versioned_bounded_and_independent_of_snapshot_protocol() {
    let v = BookView::empty("DISABLED", "disabled by applied Settings");
    let wire = encode_book_view(&v).unwrap();
    assert!(wire.starts_with("ANALYSIS1|"));
    assert_eq!(decode_book_view(&wire).unwrap(), v);
    assert!(decode_book_view("SNAP|old reader").is_err());
    assert!(decode_book_view(&format!("BOOK1|{}", " ".repeat(65537))).is_err());
}
#[test]
fn typed_edits_preserve_other_settings_and_refuse_open_sessions() {
    let mut c = SettingsCandidate::minimal("BTCUSDT");
    let old = c.clone();
    assert!(BookEdit::Toggle.stage(&mut c, SessionState::Open).is_err());
    assert_eq!(c, old);
    BookEdit::Toggle
        .stage(&mut c, SessionState::Closed)
        .unwrap();
    assert!(c.book_analysis.enabled);
    assert_eq!(c.leverage, old.leverage);
    assert_eq!(c.observation_policy, old.observation_policy);
    for edit in [
        BookEdit::Bands,
        BookEdit::Cadence,
        BookEdit::Concentration,
        BookEdit::Coverage,
        BookEdit::Depletion,
        BookEdit::Recovery,
    ] {
        edit.stage(&mut c, SessionState::Closed).unwrap();
        c.validate().unwrap();
        assert_eq!(
            decode_book_edit(&encode_book_edit(edit).unwrap()).unwrap(),
            edit
        );
    }
}
#[test]
fn one_channel_ignores_unknown_sections_but_rejects_mixed_versions_or_identity() {
    use v2_analysis_contracts::analysis_channel::*;
    let wire = encode_book_view(&BookView::empty("DISABLED", "not enabled")).unwrap();
    let mut json: serde_json::Value =
        serde_json::from_str(wire.strip_prefix("ANALYSIS1|").unwrap()).unwrap();
    json["sections"]["future_thesis"] = serde_json::json!({"version":1,"arbitrary":"future"});
    assert!(decode_analysis(&format!("ANALYSIS1|{json}"))
        .unwrap()
        .sections
        .book
        .is_some());
    json["sections"]["book"] = serde_json::Value::Null;
    let absent = format!("ANALYSIS1|{json}");
    assert!(decode_analysis(&absent).unwrap().sections.book.is_none());
    assert!(decode_book_view(&absent).is_err());
    let mut envelope = decode_analysis(&wire).unwrap();
    envelope.schema_version = 2;
    assert!(encode_analysis(&envelope).is_err());
    envelope.schema_version = 1;
    envelope.settings_revision = Some(5);
    assert!(encode_analysis(&envelope).is_err());
    envelope.settings_revision = None;
    envelope.measurement_schema_version += 1;
    assert!(encode_analysis(&envelope).is_err());
    assert_eq!(BookMetrics::default().readiness, "NO_SAMPLES");
    assert!(BookMetrics::default().p95_us.is_none());
}
#[test]
fn policy_preparation_is_bounded_and_validation_precedes_the_atomic_stage() {
    let c = SettingsCandidate::minimal("BTCUSDT");
    let next = BookEdit::Cadence
        .prepare(
            &c.book_analysis,
            c.operation_profile().policy.fast_window_us,
        )
        .unwrap();
    assert_ne!(next.sample_cadence_us, c.book_analysis.sample_cadence_us);
    assert!(BookEdit::Toggle
        .prepare(&c.book_analysis, u64::MAX)
        .is_err());
    let mut oversized = c.book_analysis.clone();
    oversized.band_edges_bps = vec![1.; 9];
    assert!(BookEdit::Toggle.prepare(&oversized, 120000000).is_err());
}
