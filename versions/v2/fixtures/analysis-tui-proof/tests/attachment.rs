use analysis_tui_proof::*;
use std::sync::{Arc, Mutex};
use v2_analysis_contracts::{analysis_channel::*, operator_book::*};

fn frame(
    a: AnalysisAssessmentView,
    settings: &v2_runtime_core::SharedSettingsSnapshot,
    at: u64,
) -> AnalysisEnvelope {
    AnalysisEnvelope {
        schema_version: 1,
        measurement_schema_version: v2_runtime_core::INTERNAL_MEASUREMENT_SCHEMA_VERSION,
        assessed_at_us: at,
        settings_revision: Some(settings.revision()),
        settings_fingerprint: Some(settings.fingerprint()),
        sections: AnalysisSections {
            assessment: Some(a),
            ..Default::default()
        },
    }
}
#[test]
fn attachment_one_existing_envelope_keeps_old_book_reader_and_optional_absence() {
    let mut h = fixture::Harness::new();
    let i = h.warm();
    let cache = Arc::new(Mutex::new(cache::LaneCache::default()));
    let mut lane = composition::CompositionLane::new(cache.clone(), h.reader.clone());
    let a = h.authority(&i);
    lane.tick(lane::Capture::Input(i), h.now, || Some(a.clone()));
    let p = attachment::capture(&cache, &a, || Some(a.clone()));
    assert_eq!(p.status, "ADVISORY");
    let e = p.explanation.as_ref().unwrap();
    assert_eq!(e.opportunity_reason, "NOT_ADMITTED");
    assert!(e.terminal_return_bits.is_none());
    assert_eq!(e.source_revision, h.settings.revision());
    assert!(Arc::ptr_eq(
        &cache.lock().unwrap().analysis.as_ref().unwrap().settings,
        &h.settings
    ));
    let mut f = frame(p, &h.settings, h.now);
    let mut b = BookView::empty("ADVISORY", "fixture");
    b.assessed_at_us = h.now;
    b.applied_revision = f.settings_revision;
    b.applied_fingerprint = f.settings_fingerprint;
    f.sections.book = Some(b.clone());
    let wire = encode_analysis(&f).unwrap();
    assert!(wire.starts_with("ANALYSIS1|"));
    assert!(wire.len() <= BOOK_WIRE_MAX_BYTES);
    #[derive(serde::Deserialize)]
    struct Old {
        sections: OldSections,
    }
    #[derive(serde::Deserialize)]
    struct OldSections {
        book: Option<BookView>,
    }
    let old: Old = serde_json::from_str(wire.strip_prefix("ANALYSIS1|").unwrap()).unwrap();
    assert_eq!(old.sections.book, Some(b.clone()));
    assert_eq!(decode_analysis(&wire).unwrap(), f);
    let old_wire = encode_book_view(&b).unwrap();
    assert!(!old_wire.contains("assessment"));
    assert!(
        decode_analysis(&old_wire)
            .unwrap()
            .sections
            .assessment
            .is_none()
    );
}
#[test]
fn attachment_rejects_mixed_identity_expiry_and_versions() {
    let mut h = fixture::Harness::new();
    let i = h.warm();
    let cache = Arc::new(Mutex::new(cache::LaneCache::default()));
    let mut lane = composition::CompositionLane::new(cache.clone(), h.reader.clone());
    let a = h.authority(&i);
    lane.tick(lane::Capture::Input(i), h.now, || Some(a.clone()));
    let p = attachment::capture(&cache, &a, || Some(a.clone()));
    let f = frame(p, &h.settings, h.now);
    let mut bad = f.clone();
    bad.settings_fingerprint = Some(42);
    assert!(encode_analysis(&bad).is_err());
    let mut bad = f.clone();
    bad.assessed_at_us = u64::MAX;
    assert!(encode_analysis(&bad).is_err());
    let mut bad = f.clone();
    bad.sections.assessment.as_mut().unwrap().schema_version = 2;
    assert!(encode_analysis(&bad).is_err());
    let mut bad = f;
    bad.sections.assessment.as_mut().unwrap().message = "x".repeat(BOOK_WIRE_MAX_BYTES + 1);
    assert!(encode_analysis(&bad).is_err());
}
#[test]
fn attachment_busy_revoked_disabled_and_superseded_results_do_not_publish_old_rows() {
    let mut h = fixture::Harness::new();
    let i = h.warm();
    let cache = Arc::new(Mutex::new(cache::LaneCache::default()));
    let mut lane = composition::CompositionLane::new(cache.clone(), h.reader.clone());
    let a = h.authority(&i);
    lane.tick(lane::Capture::Input(i.clone()), h.now, || Some(a.clone()));
    let hold = cache.lock().unwrap();
    let start = std::time::Instant::now();
    let p = attachment::capture(&cache, &a, || Some(a.clone()));
    assert!(p.explanation.is_none());
    assert!(start.elapsed().as_millis() < 100);
    drop(hold);
    let mut disabled = a.clone();
    disabled.enabled = false;
    assert!(
        attachment::capture(&cache, &disabled, || Some(disabled.clone()))
            .explanation
            .is_none()
    );
    let mut changed = a.clone();
    changed.source.sequence += 1;
    assert!(
        attachment::capture(&cache, &a, || Some(changed))
            .explanation
            .is_none()
    );
    let mut changed = a.clone();
    changed.settings = Arc::new((*a.settings).clone());
    assert!(
        attachment::capture(&cache, &a, || Some(changed))
            .explanation
            .is_none()
    );
    let _loss = h.reader.revoke();
    let now = h.authority(&i);
    assert!(
        attachment::capture(&cache, &now, || Some(now.clone()))
            .explanation
            .is_none()
    );
}
