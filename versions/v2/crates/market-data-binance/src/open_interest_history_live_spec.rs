use std::{
    thread,
    time::{Duration, Instant},
};

use crate::{
    HistoricalOpenInterestRequest, HistoricalOpenInterestSampler,
    HistoricalOpenInterestSamplerConfig,
};

const ENDPOINT: &str =
    "https://fapi.binance.com/futures/data/openInterestHist?symbol=BTCUSDT&period=5m&limit=30";

#[test]
#[ignore = "requires credential-free Binance public network access"]
fn credential_free_history_sampler_returns_a_bounded_dataset_only_page() {
    let mut sampler = HistoricalOpenInterestSampler::start(HistoricalOpenInterestSamplerConfig {
        endpoint: ENDPOINT.to_owned(),
        request: HistoricalOpenInterestRequest {
            symbol: "BTCUSDT".to_owned(),
            period: "5m".to_owned(),
            limit: 30,
            future_tolerance_us: 1_000_000,
            source_revision: 501,
            source_fingerprint: 9_001,
            sampler_generation: 1,
            request_sequence: 0,
        },
        poll_interval: Duration::from_secs(300),
        recovery_backoff: Duration::from_millis(100),
    })
    .expect("start historical OI sampler");
    let deadline = Instant::now() + Duration::from_secs(15);
    let batch = loop {
        if let Some(batch) = sampler.poll().expect("poll historical OI") {
            break batch;
        }
        assert!(
            Instant::now() < deadline,
            "historical OI endpoint did not answer"
        );
        thread::sleep(Duration::from_millis(25));
    };

    assert!(!batch.rows.is_empty());
    assert!(batch.rows.len() <= 30);
    assert!(batch.charged_bytes > 0);
    assert!(batch.charged_bytes <= batch.rows.len() * 256);
    assert!(
        batch
            .rows
            .windows(2)
            .all(|rows| rows[0].period_end_us < rows[1].period_end_us)
    );
    assert!(batch.rows.iter().all(|row| {
        row.symbol == "BTCUSDT"
            && row.period == "5m"
            && row.source_revision == 501
            && row.source_fingerprint == 9_001
            && row.sampler_generation == 1
            && row.request_sequence > 0
            && row.received_at_us >= row.request_started_us
    }));
    let status = sampler.status();
    assert_eq!(status.queue_capacity, 32);
    assert_eq!(status.dropped_rows, 0);
    sampler.shutdown().expect("bounded shutdown");
}
