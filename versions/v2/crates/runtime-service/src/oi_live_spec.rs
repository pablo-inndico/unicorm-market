//! Credential-free provider facts through canonical acceptance and published OI.
use super::*;
use crate::observation_pipeline::OpenInterestFixture;
use v2_market_data_binance::{
    HistoricalOpenInterestRequest, HistoricalOpenInterestSampler,
    HistoricalOpenInterestSamplerConfig, OpenInterestConfig, OpenInterestPoller,
};

#[test]
#[cfg(unix)]
#[ignore = "credential-free Binance current/history to actual published OI; isolated child"]
fn live_current_and_history_reach_the_published_oi_snapshot() {
    diagnostic_unit_child(
        "observation_pipeline_spec::oi_live_spec::live_current_and_history_reach_the_published_oi_snapshot",
        || {
            let mut fixture = OpenInterestFixture::new(false);
            let mut config = OpenInterestConfig::btcusdt();
            config.symbol = fixture.settings.pair().as_str().into();
            config.cadence =
                Duration::from_micros(fixture.settings.candidate().open_interest_poll_us);
            config.source_revision = fixture.settings.revision();
            config.source_fingerprint = fixture.settings.fingerprint();
            let current = OpenInterestPoller::start(config).unwrap();
            let mut history = HistoricalOpenInterestSampler::start(
                HistoricalOpenInterestSamplerConfig::binance_usdm(
                    HistoricalOpenInterestRequest {
                        symbol: fixture.settings.pair().as_str().into(),
                        period: "5m".into(),
                        limit: 30,
                        future_tolerance_us: fixture.settings.candidate().max_cross_source_skew_us,
                        source_revision: fixture.settings.revision(),
                        source_fingerprint: fixture.settings.fingerprint(),
                        sampler_generation: 1,
                        request_sequence: 0,
                    },
                    Duration::from_secs(300),
                    Duration::from_micros(fixture.settings.candidate().recovery_backoff_us),
                ),
            )
            .unwrap();
            let deadline = Instant::now() + Duration::from_secs(15);
            let mut seen = 0;
            let mut previous: Option<v2_market_observation::CurrentOpenInterestView> = None;
            let mut batch = None;
            while seen < 2 || batch.is_none() {
                if seen < 2
                    && let Some(event) = current.poll().unwrap()
                {
                    let MarketEvent::OpenInterest(sample) = &event else {
                        panic!("current provider returned another event kind")
                    };
                    let expected = sample.clone();
                    fixture.set_current_status(current.status());
                    let published = fixture.accept_current(event);
                    let actual = published.current.unwrap();
                    assert_eq!(actual.open_interest_base, expected.open_interest_base);
                    assert_eq!(expected.source.venue, SourceVenue::FuturesPerpetual);
                    assert_eq!(expected.source.instrument, fixture.settings.pair().as_str());
                    let identity = ProviderSampleIdentity::new(
                        ObservationSourceIdentity::new(
                            VenueId::Binance,
                            MarketFamily::UsdM,
                            PairIdentity::new(&expected.source.instrument).unwrap(),
                            SourceRoute::CurrentOpenInterest,
                            IdentityProvenance::CompatibilityRoute,
                            1,
                            fixture.settings.revision(),
                            fixture.settings.fingerprint(),
                        ),
                        expected.source.sequence,
                        expected.source.event_time_us,
                        expected.source.receive_time_us,
                    )
                    .unwrap();
                    assert_eq!(actual.identity, identity);
                    assert_eq!(
                        actual.requested_cadence_us,
                        fixture.settings.candidate().open_interest_poll_us
                    );
                    assert_eq!(actual.requested_cadence_us, expected.requested_cadence_us);
                    assert_eq!(actual.observed_cadence_us, expected.observed_cadence_us);
                    assert_eq!(actual.rate_limited, expected.rate_limited);
                    let published_at_us = fixture.published_at_us();
                    assert!(published_at_us >= identity.receive_time_us);
                    let age_us = published_at_us - identity.receive_time_us;
                    assert!(age_us <= fixture.settings.candidate().open_interest_freshness_us);
                    if let Some(previous) = previous {
                        let inputs = published.relative_inputs.unwrap();
                        assert_eq!(inputs.current, identity);
                        assert_eq!(inputs.previous, Some(previous.identity));
                        assert_eq!(inputs.mark, None);
                        assert_eq!(
                            actual.observed_cadence_us,
                            Some(identity.receive_time_us - previous.identity.receive_time_us)
                        );
                        if previous.open_interest_base == 0.0 {
                            assert_eq!(published.relative_change.value, None);
                            assert!(
                                published
                                    .relative_change
                                    .limitations
                                    .contains(LimitationCode::ZeroDenominator)
                            );
                        } else {
                            assert_eq!(
                                published.relative_change.value,
                                Some(
                                    (actual.open_interest_base - previous.open_interest_base)
                                        / previous.open_interest_base
                                )
                            );
                        }
                    } else {
                        assert_eq!(published.relative_inputs, None);
                        assert_eq!(actual.observed_cadence_us, None);
                    }
                    previous = Some(actual);
                    println!(
                        "OI_LIVE_SAMPLE=sequence={};event_us={};receive_us={};published_us={published_at_us};age_us={age_us};requested_cadence_us={};observed_cadence_us={:?}",
                        identity.provider_sequence,
                        identity.event_time_us,
                        identity.receive_time_us,
                        actual.requested_cadence_us,
                        actual.observed_cadence_us
                    );
                    assert!(
                        actual
                            .limitations
                            .contains(LimitationCode::ProviderUnitNotExplicit)
                    );
                    seen += 1;
                }
                if batch.is_none() {
                    batch = history.poll().unwrap();
                }
                assert!(
                    Instant::now() < deadline,
                    "live source deadline: current={:?} historical={:?}",
                    current.status(),
                    history.status()
                );
                if seen < 2 || batch.is_none() {
                    std::thread::sleep(Duration::from_millis(25));
                }
            }
            let batch = batch.unwrap();
            assert!(!batch.rows.is_empty());
            assert!(batch.rows.len() <= 30);
            let before = fixture.publish();
            for row in &batch.rows {
                fixture.historical_row(row);
            }
            fixture.history_quality(history.status());
            let published = fixture.publish();
            assert_eq!(published.current, before.current);
            assert_eq!(published.relative_inputs, before.relative_inputs);
            assert_eq!(published.history.received_rows, batch.rows.len() as u64);
            assert_eq!(published.history.lost_rows, batch.rows.len() as u64);
            assert!(
                published
                    .history
                    .limitations
                    .contains(LimitationCode::RecordingDisabled)
            );
            assert!(
                !fixture.root.exists(),
                "recording-OFF created a fixture dataset root"
            );
            println!(
                "OI_LIVE_PUBLICATION=current_samples={seen};history_rows={};revision={};fingerprint={:016x};current_value={};relative_value={:?};current_status={:?};history_status={:?};history_online=false;recording=false",
                batch.rows.len(),
                fixture.settings.revision(),
                fixture.settings.fingerprint(),
                published.current.unwrap().open_interest_base,
                published.relative_change.value,
                current.status(),
                history.status()
            );
            let (_, joined) = history.finish();
            joined.expect("actual historical sampler join");
            fixture.close().unwrap();
            drop(fixture);
            // The frozen current poller exposes stop-only Drop, not a join receipt.
            drop(current);
            println!(
                "OI_LIVE_CLEANUP=history_joined=true;fixture_closed=true;current_individual_join=false;current_containment=owned_child_exit_and_reaping"
            );
        },
    );
}
