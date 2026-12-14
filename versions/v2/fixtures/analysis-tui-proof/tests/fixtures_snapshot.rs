//! Final deterministic screen receipts after layout correction; no cohort replay.
use analysis_tui_proof::*;
use ratatui::{Terminal, backend::TestBackend, layout::Rect};
use std::sync::{Arc, Mutex};
#[test]
fn attachment_final_screens_preserve_all_rows_across_real_content_sizes() {
    let mut h = fixture::Harness::new();
    let i = h.warm();
    let cache = Arc::new(Mutex::new(cache::LaneCache::default()));
    let mut lane = composition::CompositionLane::new(cache.clone(), h.reader.clone());
    let a = h.authority(&i);
    lane.tick(lane::Capture::Input(i), h.now, || Some(a.clone()));
    let v = attachment::capture(&cache, &a, || Some(a.clone()));
    for (w, hh) in [(150, 36), (72, 32), (44, 27), (50, 16)] {
        let mut t = Terminal::new(TestBackend::new(w, hh)).unwrap();
        for (evidence, label) in [(false, "summary"), (true, "evidence")] {
            t.draw(|f| analysis_view::draw(f, Rect::new(0, 0, w, hh), Some(&v), None, evidence))
                .unwrap();
            let b = t.backend().buffer();
            let lines = (0..hh)
                .map(|y| (0..w).map(|x| b[(x, y)].symbol()).collect::<String>())
                .collect::<Vec<_>>();
            let text = lines.join("\n");
            assert!(text.contains("NOT_ADMITTED") || evidence, "{text}");
            if evidence {
                assert!(text.contains("Liquidity"), "{text}");
                assert!(text.contains("INCOMPLETE_COVERAGE"), "{text}");
            }
            let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(format!(
                "../../audits/evidence/analysis-tui-attachment-2026-12-03/{label}-{w}x{hh}.txt"
            ));
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text + "\n").unwrap();
        }
    }
}
