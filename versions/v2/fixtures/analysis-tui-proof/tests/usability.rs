use analysis_tui_proof::*;
use ratatui::{Terminal, backend::TestBackend};
use std::sync::{Arc, Mutex};
use std::time::Instant;
use v2_analysis_contracts::{analysis_channel::*, operator_book::BOOK_WIRE_MAX_BYTES};
#[test]
fn attachment_one_bounded_publication_render_cohort_and_readable_columns() {
    let mut h = fixture::Harness::new();
    let i = h.warm();
    let cache = Arc::new(Mutex::new(cache::LaneCache::default()));
    let mut lane = composition::CompositionLane::new(cache.clone(), h.reader.clone());
    let a = h.authority(&i);
    lane.tick(lane::Capture::Input(i), h.now, || Some(a.clone()));
    let before = Arc::strong_count(&cache.lock().unwrap().analysis.as_ref().unwrap().input);
    let start = Instant::now();
    let mut timing = v2_runtime_core::LatencyWindow::new(128);
    let mut largest = 0;
    let mut wide = Terminal::new(TestBackend::new(150, 36)).unwrap();
    for _ in 0..128 {
        let t = Instant::now();
        let p = attachment::capture(&cache, &a, || Some(a.clone()));
        let v = AnalysisEnvelope {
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
        let wire = encode_analysis(&v).unwrap();
        largest = largest.max(wire.len());
        let decoded = decode_analysis(&wire).unwrap();
        wide.draw(|f| {
            analysis_view::draw(
                f,
                f.area(),
                decoded.sections.assessment.as_ref(),
                None,
                true,
            )
        })
        .unwrap();
        timing.observe(t.elapsed().as_micros() as u64);
    }
    assert!(start.elapsed().as_secs() < 20);
    assert!(largest <= BOOK_WIRE_MAX_BYTES);
    assert_eq!(
        Arc::strong_count(&cache.lock().unwrap().analysis.as_ref().unwrap().input),
        before
    );
    let b = wide.backend().buffer();
    let text = (0..36)
        .map(|y| (0..150).map(|x| b[(x, y)].symbol()).collect::<String>())
        .collect::<Vec<_>>();
    let heading = text
        .iter()
        .find(|l| l.contains("EVIDENCE") && l.contains("VALUE"))
        .unwrap();
    let row = text.iter().find(|l| l.contains("Depth imbalance")).unwrap();
    assert_eq!(heading.find("EVIDENCE"), row.find("Depth imbalance"));
    assert_eq!(heading.find("UNIT"), row.find("ratio"));
    let d = timing.distribution();
    eprintln!(
        "ATTACHMENT_COHORT turns=128 p50_us={} p95_us={} p99_us={} max_us={} wall_us={} max_response_bytes={} retained_input_count={}",
        d.p50_us.unwrap(),
        d.p95_us.unwrap(),
        d.p99_us.unwrap(),
        d.max_us.unwrap(),
        start.elapsed().as_micros(),
        largest,
        before
    );
    for (w, hh) in [(150, 36), (72, 32), (44, 27)] {
        let mut terminal = Terminal::new(TestBackend::new(w, hh)).unwrap();
        let p = attachment::capture(&cache, &a, || Some(a.clone()));
        for (evidence, label) in [(false, "summary"), (true, "evidence")] {
            terminal
                .draw(|f| analysis_view::draw(f, f.area(), Some(&p), None, evidence))
                .unwrap();
            let b = terminal.backend().buffer();
            let lines = (0..hh)
                .map(|y| (0..w).map(|x| b[(x, y)].symbol()).collect::<String>())
                .collect::<Vec<_>>();
            let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(format!(
                "../../audits/evidence/analysis-tui-attachment-2026-12-03/{label}-{w}x{hh}.txt"
            ));
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, lines.join("\n") + "\n").unwrap();
        }
    }
}
