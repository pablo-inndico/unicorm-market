#![allow(dead_code)]
#[path = "../../../../fixtures/baseline-input.rs"]
mod inputs;
pub use inputs::NOW;
use std::sync::Arc;
use v2_analysis_contracts::*;
pub type Fixture = (Arc<AnalysisInputView>, AnalysisReadContext);
pub fn fixture() -> Fixture {
    inputs::fixture()
}
pub fn plan(f: &Fixture, rows: usize) -> ForwardEvaluationPlan {
    let h = f.1.settings.candidate().operation_horizon_us;
    ForwardEvaluationPlan {
        schema_version: 1,
        settings: f.1.settings.clone(),
        fit: EvaluationWindow {
            start_us: NOW,
            end_us: NOW + 3 * h,
        },
        calibration: EvaluationWindow {
            start_us: NOW + 3 * h,
            end_us: NOW + 6 * h,
        },
        test: EvaluationWindow {
            start_us: NOW + 6 * h,
            end_us: NOW + 12 * h,
        },
        max_rows: rows,
        available_bytes: 16 * 1024 * 1024,
    }
}
pub fn sample(f: &Fixture, at: u64, price: f64, seq: u64) -> Fixture {
    let mut input = (*f.0).clone();
    input.assessed_at_us = at;
    input.evidence = None;
    input.book = None;
    let p = input.context.as_mut().unwrap();
    let n = Arc::make_mut(&mut p.snapshot);
    n.last_tick_us = at;
    n.last_sample_index = Some(at / n.cadence_us);
    n.fast.mid_price = Some(price);
    n.slow.mid_price = Some(price);
    let s = Arc::make_mut(p.source.as_mut().unwrap());
    s.event_at_us = at;
    s.received_at_us = at;
    s.calculated_at_us = at;
    s.published_at_us = at;
    s.current.sequence = seq;
    s.publication_revision = seq;
    let mut c = f.1.clone();
    c.as_of_us = at;
    c.sources = vec![s.current.clone()];
    (Arc::new(input), c)
}
pub fn observe(e: &mut v2_market_analysis::ForwardEvaluator, s: Fixture) {
    e.observe(s.0, &s.1).unwrap();
}
pub fn close(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-8, "{a} != {b}");
}
