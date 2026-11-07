use super::*;
use std::{
    sync::atomic::Ordering,
    time::{Duration, Instant},
};
use v2_market_data_binance::{
    HistoricalOpenInterestRequest, HistoricalOpenInterestSampler,
    HistoricalOpenInterestSamplerConfig, SampledWorkerReason,
};
use v2_market_observation::{LimitationCode, ObservationAvailability};
mod server;

#[test]
fn historical_absolute_timeout_reaches_published_quality_while_current_inputs_continue() {
    let mut server = server::Server::start();
    let mut fixture = Fixture::new(false);
    let mut sampler = HistoricalOpenInterestSampler::start(HistoricalOpenInterestSamplerConfig {
        endpoint: server.url.clone(),
        request: HistoricalOpenInterestRequest {
            symbol: fixture.settings.pair().as_str().into(),
            period: "5m".into(),
            limit: 30,
            future_tolerance_us: fixture.settings.candidate().max_cross_source_skew_us,
            source_revision: fixture.settings.revision(),
            source_fingerprint: fixture.settings.fingerprint(),
            sampler_generation: 9,
            request_sequence: 0,
        },
        poll_interval: Duration::from_secs(300),
        recovery_backoff: Duration::from_micros(fixture.settings.candidate().recovery_backoff_us),
    })
    .unwrap();
    let started = Instant::now();
    let deadline = started + Duration::from_secs(5);
    let mut progress = 0;
    let timeout = loop {
        assert!(
            Instant::now() < deadline,
            "actual historical timeout never became observable: {:?}",
            sampler.status()
        );
        if server.accepted.load(Ordering::Acquire) {
            progress += 1;
            let published = fixture.current(100.0 + f64::from(progress));
            assert_eq!(
                published.current.unwrap().open_interest_base,
                100.0 + f64::from(progress)
            );
        }
        let status = sampler.status();
        if status.worker.reason == SampledWorkerReason::Timeout {
            break status;
        }
        std::thread::sleep(Duration::from_millis(10));
    };
    assert!(started.elapsed() >= Duration::from_millis(1_800));
    assert!(progress >= 10);
    let source =
        crate::observation_pipeline::open_interest_source::supervisor::HistorySupervisorStatus {
            enabled: true,
            generation: 9,
            start_failed: false,
            settings: Some(fixture.settings.clone()),
            worker: Some(timeout.clone()),
            requests: timeout.worker.requests,
            rate_limits: timeout.worker.rate_limits,
            dropped_rows: timeout.dropped_rows,
            retirement: Default::default(),
        };
    let quality = crate::observation_pipeline::open_interest_source::map_history_quality(
        &source,
        &fixture.settings,
        1,
        crate::now_us(),
    )
    .unwrap();
    let published = fixture.submit(mapper::direct_work_item(quality, &fixture.settings).unwrap());
    assert_eq!(
        published.history.source_availability,
        ObservationAvailability::Unavailable
    );
    assert!(
        published
            .history
            .source_limitations
            .contains(LimitationCode::SourceUnavailable)
    );
    assert!(published.history.requests >= 1);
    assert_eq!(published.history.received_rows, 0);
    assert!(published.current.is_some());
    assert!(published.relative_change.value.is_some());
    let (_, joined) = sampler.finish();
    joined.expect("actual historical sampler join");
    let deadline = Instant::now() + Duration::from_secs(1);
    while !server.peer_closed.load(Ordering::Acquire) {
        assert!(Instant::now() < deadline, "request socket was not released");
        std::thread::sleep(Duration::from_millis(1));
    }
    server.close();
    fixture.close().unwrap();
}
