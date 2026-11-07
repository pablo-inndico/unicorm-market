use super::*;
use v2_runtime_core::{OpenInterestSample, SourceIdentity, SourceVenue};

fn sample(sequence: u64) -> MarketEvent {
    MarketEvent::OpenInterest(OpenInterestSample {
        source: SourceIdentity {
            venue: SourceVenue::FuturesPerpetual,
            instrument: "BTCUSDT".to_owned(),
            sequence,
            event_time_us: sequence,
            receive_time_us: sequence,
            source_revision: 1,
            source_fingerprint: 2,
        },
        open_interest_base: 100.0,
        requested_cadence_us: 1_000_000,
        observed_cadence_us: None,
        rate_limited: false,
    })
}

#[test]
fn sampled_source_queue_is_bounded_and_reports_high_water() {
    let (sender, receiver) = mpsc::sync_channel(1);
    let depth = AtomicU64::new(0);
    let high_water = AtomicU64::new(0);

    assert!(!publish_sample(&sender, sample(1), &depth, &high_water, 1));
    assert!(publish_sample(&sender, sample(2), &depth, &high_water, 1));
    assert_eq!(depth.load(Ordering::Relaxed), 1);
    assert_eq!(high_water.load(Ordering::Relaxed), 1);
    assert!(receiver.try_recv().is_ok());
}

#[test]
fn sampled_source_exposes_bounded_request_latency() {
    let status = Mutex::new(OpenInterestStatus::default());
    let mut latency = LatencyWindow::with_readiness(2, 2);
    latency.observe(10);
    latency.observe(20);
    latency.observe(30);
    update_request_latency(&status, latency.distribution());

    let status = status.lock().expect("status");
    assert_eq!(status.request_latency.count, 2);
    assert_eq!(status.request_latency.current_us, Some(30));
    assert_eq!(status.request_latency.p95_us, Some(30));
}
