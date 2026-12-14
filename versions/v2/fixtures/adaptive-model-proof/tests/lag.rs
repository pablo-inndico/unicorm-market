mod common;
use common::*;
use std::{sync::Arc, time::Instant};
use v2_market_analysis::*;
#[test]
fn a_bounded_actual_online_cohort_with_learning_attached_stays_within_lane_limits() {
    let mut w = world();
    let registry = Arc::new(ModelRegistry::new());
    registry.reset(w.native.settings.clone()).unwrap();
    registry
        .install_reference(
            model(
                &w.native.settings,
                v2_analysis_contracts::BaselineModel::B0,
                0.,
            ),
            w.native.now,
        )
        .unwrap();
    w.worker.attach_models(registry);
    let mut timings = Vec::with_capacity(64);
    let mut peak = 0;
    for _ in 0..64 {
        let start = Instant::now();
        w.advance(11);
        timings.push(start.elapsed().as_micros());
        let c = w.cache.lock().unwrap();
        peak = peak.max(c.analysis_owned_bytes);
        assert!(c.analysis.is_some());
    }
    timings.sort_unstable();
    let p95 = timings[60];
    let p99 = timings[63];
    println!(
        "synthetic_actual_boundary samples=64 p95_us={p95} p99_us={p99} online_owned_peak_bytes={peak}; not a Binance/L1000/RSS claim"
    );
    assert!(p95 <= 5000 && p99 <= 10000);
    assert!(peak <= 8 * 1024 * 1024);
}
