mod common;
use adaptive_model_proof::learning_view;
use common::*;
use ratatui::{Terminal, backend::TestBackend};
use v2_analysis_contracts::{operator_adaptive::*, *};
#[test]
fn snapshot_only_learning_display_has_aligned_settings_and_explicit_shadow_status() {
    let s = settings();
    let mut v = AdaptiveView::new(Some(&s), s.candidate().adaptive_model, false);
    let mut life = ModelLifecycle::new(s, 10);
    life.state = LearningState::Evaluating;
    life.active_id = Some(ArtifactDigest([1; 32]));
    life.candidate_id = Some(ArtifactDigest([2; 32]));
    v.lifecycle = Some(LifecycleView::from(&life));
    for (width, height) in [(120, 30), (60, 24), (30, 12)] {
        let mut t = Terminal::new(TestBackend::new(width, height)).unwrap();
        t.draw(|f| learning_view::draw(f, f.area(), Some(&v), true))
            .unwrap();
        let b = t.backend().buffer();
        let text = (0..height)
            .map(|y| (0..width).map(|x| b[(x, y)].symbol()).collect::<String>())
            .collect::<Vec<_>>()
            .join("\n");
        assert!(text.contains("SHADOW"));
        if width >= 60 {
            assert!(text.contains("SELECTED"));
            assert!(text.contains("RUNTIME"));
            assert!(text.contains("EVALUATING"));
            assert!(text.contains("Ctrl+P"));
        }
    }
}
