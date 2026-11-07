use super::*;

#[test]
fn latency_window_is_bounded_and_reports_percentiles() {
    let mut window = LatencyWindow::with_readiness(4, 4);
    for value in [10, 20, 30, 40, 50] {
        window.observe(value);
    }
    let summary = window.summary();
    assert_eq!(summary.count, 4);
    assert_eq!(summary.p50_us, 40);
    assert_eq!(summary.p95_us, 50);
    assert_eq!(summary.p99_us, 50);
    assert_eq!(summary.max_us, 50);
    let distribution = window.distribution();
    assert_eq!(distribution.current_us, Some(50));
    assert_eq!(distribution.capacity, 4);
    assert_eq!(distribution.readiness, LatencyReadiness::Ready);
    assert_eq!(distribution.p95_us, Some(50));
}

#[test]
fn empty_and_thin_latency_windows_are_not_measured_zero() {
    let mut window = LatencyWindow::with_readiness(8, 3);
    let empty = window.distribution();
    assert_eq!(empty.readiness, LatencyReadiness::NoSamples);
    assert_eq!(empty.current_us, None);
    assert_eq!(empty.p50_us, None);

    window.observe(12);
    let warming = window.distribution();
    assert_eq!(warming.readiness, LatencyReadiness::Warming);
    assert_eq!(warming.current_us, Some(12));
    assert_eq!(warming.p99_us, Some(12));

    window.observe_clock_skew();
    let skewed = window.distribution();
    assert_eq!(skewed.readiness, LatencyReadiness::ClockSkew);
    assert_eq!(skewed.current_us, None);
    assert_eq!(skewed.rejected_samples, 1);
}
