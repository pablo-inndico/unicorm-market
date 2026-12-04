use analysis_tui_proof::*;
use std::sync::{Arc, Mutex};
use v2_analysis_contracts::analysis_channel::*;
fn cached() -> (
    fixture::Harness,
    Arc<Mutex<cache::LaneCache>>,
    cache::CurrentAuthority,
) {
    let mut h = fixture::Harness::new();
    let i = h.warm();
    let cache = Arc::new(Mutex::new(cache::LaneCache::default()));
    let mut lane = composition::CompositionLane::new(cache.clone(), h.reader.clone());
    let a = h.authority(&i);
    lane.tick(lane::Capture::Input(i), h.now, || Some(a.clone()));
    (h, cache, a)
}
#[test]
fn attachment_completion_rechecks_canonical_age_even_when_independent_flow_is_fresh() {
    let (h, cache, mut a) = cached();
    // An independently fresh flow can outlive the canonical book's freshness budget.
    let r = h.reader.read(&h.settings, h.now).unwrap();
    let mut input = (*r.input).clone();
    input.context = None;
    let result = v2_market_analysis::compose_unadmitted(Arc::new(input), &r.context).unwrap();
    a.source.received_at_us = h.now - h.settings.candidate().stale_after_us + 1;
    {
        let mut c = cache.lock().unwrap();
        c.source = Some(a.source);
        c.analysis = Some(result);
    }
    let mut later = a.clone();
    later.assessed_at_us += 2;
    assert!(
        attachment::capture(&cache, &a, || Some(later))
            .explanation
            .is_none()
    );
}
#[test]
fn attachment_header_cannot_replace_qualified_canonical_generation_or_sequence() {
    let (h, cache, a) = cached();
    let p = attachment::capture(&cache, &a, || Some(a.clone()));
    let f = AnalysisEnvelope {
        schema_version: 1,
        measurement_schema_version: v2_runtime_core::INTERNAL_MEASUREMENT_SCHEMA_VERSION,
        assessed_at_us: h.now,
        settings_revision: Some(h.settings.revision()),
        settings_fingerprint: Some(h.settings.fingerprint()),
        sections: AnalysisSections {
            assessment: Some(p),
            ..Default::default()
        },
    };
    let mut wrong = f.clone();
    wrong
        .sections
        .assessment
        .as_mut()
        .unwrap()
        .source_generation += 1;
    assert!(encode_analysis(&wrong).is_err());
    let mut wrong = f;
    wrong.sections.assessment.as_mut().unwrap().sequence = 1;
    assert!(encode_analysis(&wrong).is_err());
}
#[test]
fn attachment_compact_evidence_fits_actual_eighty_by_twentyfour_app_content() {
    use ratatui::{Terminal, backend::TestBackend, layout::Rect};
    let (_, cache, a) = cached();
    let p = attachment::capture(&cache, &a, || Some(a.clone()));
    let mut t = Terminal::new(TestBackend::new(80, 24)).unwrap();
    t.draw(|f| analysis_view::draw(f, Rect::new(30, 4, 50, 16), Some(&p), None, true))
        .unwrap();
    let text = t
        .backend()
        .buffer()
        .content()
        .iter()
        .map(|c| c.symbol())
        .collect::<String>();
    for expected in [
        "Spread",
        "Depth imbalance",
        "Fast volatility",
        "Slow volatility",
        "Executed imbalance",
        "Liquidity",
        "INCOMPLETE_COVERAGE",
    ] {
        assert!(text.contains(expected), "missing {expected}: {text}");
    }
}
