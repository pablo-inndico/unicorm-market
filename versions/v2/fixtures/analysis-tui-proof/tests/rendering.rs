use analysis_tui_proof::*;
use ratatui::{Terminal, backend::TestBackend};
use std::sync::{Arc, Mutex};
use v2_analysis_contracts::{analysis_channel::*, operator_explanation::*};
fn captured() -> AnalysisAssessmentView {
    let mut h = fixture::Harness::new();
    let i = h.warm();
    let cache = Arc::new(Mutex::new(cache::LaneCache::default()));
    let mut lane = composition::CompositionLane::new(cache.clone(), h.reader.clone());
    let a = h.authority(&i);
    lane.tick(lane::Capture::Input(i), h.now, || Some(a.clone()));
    attachment::capture(&cache, &a, || Some(a.clone()))
}
fn paint(
    v: Option<&AnalysisAssessmentView>,
    error: Option<&str>,
    width: u16,
    height: u16,
    evidence: bool,
) -> String {
    let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
    terminal
        .draw(|f| analysis_view::draw(f, f.area(), v, error, evidence))
        .unwrap();
    let b = terminal.backend().buffer();
    (0..height)
        .map(|y| (0..width).map(|x| b[(x, y)].symbol()).collect::<String>())
        .collect::<Vec<_>>()
        .join("\n")
}
#[test]
fn attachment_render_wide_and_compact_preserve_native_readings_and_reasons() {
    let v = captured();
    for (w, h) in [(150, 36), (72, 32), (44, 27)] {
        let summary = paint(Some(&v), None, w, h, false);
        assert!(summary.contains("Thesis"), "{summary}");
        assert!(summary.contains("NOT_ADMITTED"), "{summary}");
        assert!(summary.contains("Terminal range"), "{summary}");
        assert!(!summary.contains("confidence"));
        let evidence = paint(Some(&v), None, w, h, true);
        assert!(evidence.contains("Depth imbalance"), "{evidence}");
        assert!(evidence.contains("Executed imbalance"), "{evidence}");
        assert!(evidence.contains("INCOMPLETE_COVERAGE"), "{evidence}");
        if w >= 100 {
            assert!(evidence.contains("VALUE"));
            assert!(evidence.contains("UNIT"));
            assert!(evidence.contains("SOURCE"));
        }
    }
    let s = paint(Some(&v), None, 150, 36, false);
    assert!(s.contains("p95"));
    assert!(s.contains("hash"));
}
#[test]
fn attachment_render_absence_stale_and_disabled_never_retain_old_numeric_rows() {
    let v = captured();
    for message in [
        "Display expired; refresh pending",
        "Runtime identity changed",
        "Analytical connection unavailable",
    ] {
        let s = paint(Some(&v), Some(message), 80, 26, true);
        assert!(s.contains(message));
        assert!(!s.contains("Executed imbalance"));
        assert!(!s.contains("BID_HEAVY"));
    }
    let old = paint(None, None, 80, 26, false);
    assert!(old.contains("not supplied"));
    let d = AnalysisAssessmentView::unavailable(
        "DISABLED",
        v2_analysis_contracts::InputReason::NotAdmitted,
        0,
        0,
    );
    let s = paint(Some(&d), None, 80, 26, false);
    assert!(s.contains("DISABLED"));
    assert!(s.contains("F10"));
    assert!(!s.contains("q50"));
}
#[path = "../../../crates/market-analysis/tests/explanation_common/mod.rs"]
mod explanation_common;
#[test]
fn attachment_render_available_range_is_exact_original_quantiles_not_hit_probability() {
    let f = explanation_common::fixture();
    let e = project_explanation(&explanation_common::explain(&f)).unwrap();
    let mut v = captured();
    v.explanation = Some(e.clone());
    let s = paint(Some(&v), None, 160, 36, false);
    assert!(s.contains("q10"));
    assert!(s.contains("q50"));
    assert!(s.contains("q90"));
    for value in e.terminal_return_bits.unwrap().map(f64::from_bits) {
        assert!(s.contains(&format!("{value:.4}")), "{s}");
    }
    assert!(s.contains("not a hit probability"));
}
