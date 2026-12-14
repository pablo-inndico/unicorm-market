//! ONE finite new-estimator cohort, no source/replay/workspace campaign.
mod estimator_common;
use estimator_common::*;
use std::{
    sync::Arc,
    time::{Duration, Instant},
};
use v2_analysis_contracts::*;
use v2_market_analysis::*;
use v2_runtime_core::LatencyWindow;
#[test]
fn immutable_prepared_inference_is_bounded_and_does_not_retain_turn_history() {
    let (a, r, input) = fixture(BaselineModel::C1);
    let prepared = prepare_baseline(a, &r).unwrap();
    let bytes = prepared.requested_owned_bytes().unwrap();
    let estimator = BaselineEstimator::new(prepared.clone());
    let initial = Arc::strong_count(&input);
    let mut times = LatencyWindow::new(2000);
    let start = Instant::now();
    for _ in 0..2000 {
        let began = Instant::now();
        let out = estimator.estimate(&input, NOW).unwrap();
        assert!(out.estimate.is_some());
        times.observe(began.elapsed().as_micros() as u64);
    }
    let d = times.distribution();
    assert!(
        d.p95_us.unwrap() < 5000 && d.p99_us.unwrap() < 10000,
        "{d:?}"
    );
    assert!(start.elapsed() < Duration::from_secs(20));
    assert_eq!(Arc::strong_count(&input), initial);
    assert_eq!(prepared.requested_owned_bytes().unwrap(), bytes);
    assert!(bytes + input.selection.requested_bytes < r.available_bytes);
    eprintln!(
        "INFERENCE samples=2000 p50={:?} p95={:?} p99={:?} max={:?} prepared_bytes={} input_bytes={} wall_us={}",
        d.p50_us,
        d.p95_us,
        d.p99_us,
        d.max_us,
        bytes,
        input.selection.requested_bytes,
        start.elapsed().as_micros()
    );
}
