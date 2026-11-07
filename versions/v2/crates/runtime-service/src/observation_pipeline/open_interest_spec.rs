use v2_market_observation::{
    DataClass, HistoricalOpenInterestDatasetStatus, HistoricalRecorderState, LimitationCode,
    MarketFamily, ObservationAvailability, ObservationFamily, ObservationPayload, SourceRoute,
};
use v2_runtime_core::{
    MarketEvent, OpenInterestSample, SettingsCandidate, SettingsPort, SourceIdentity, SourceVenue,
};

use super::ObservationPipeline;
use super::mapper::map_accepted_event_with_open_interest_generation;
use super::open_interest_source::supervisor::HistorySupervisorStatus;
use super::open_interest_source::{
    map_current_quality, map_current_start_failure_quality, map_historical_open_interest,
    map_history_quality,
};

fn settings() -> v2_runtime_core::SharedSettingsSnapshot {
    let port = SettingsPort::new();
    let mut candidate = SettingsCandidate::minimal("BTCUSDT");
    candidate.observation_policy.current_open_interest_bridge = true;
    port.apply(candidate).expect("valid OI bridge settings")
}

fn event(
    settings: &v2_runtime_core::SharedSettingsSnapshot,
    instrument: &str,
    value: f64,
) -> MarketEvent {
    MarketEvent::OpenInterest(OpenInterestSample {
        source: SourceIdentity {
            venue: SourceVenue::FuturesPerpetual,
            instrument: instrument.to_owned(),
            sequence: 17,
            event_time_us: 1_000,
            receive_time_us: 1_005,
            source_revision: settings.revision(),
            source_fingerprint: settings.fingerprint(),
        },
        open_interest_base: value,
        requested_cadence_us: settings.candidate().open_interest_poll_us,
        observed_cadence_us: Some(settings.candidate().open_interest_poll_us + 7),
        rate_limited: false,
    })
}

#[test]
fn accepted_current_oi_maps_once_with_exact_identity_and_compatibility_limitation() {
    let settings = settings();
    let event = event(&settings, "BTCUSDT", 42.5);
    let unchanged = event.clone();

    let item = map_accepted_event_with_open_interest_generation(&event, &settings, 7)
        .expect("valid current OI companion");

    assert_eq!(
        event, unchanged,
        "companion mapping must not mutate the event"
    );
    assert_eq!(
        item.observation.header.data_class,
        DataClass::ProviderAggregateSample
    );
    assert_eq!(
        item.observation.header.family,
        ObservationFamily::CurrentOpenInterest
    );
    let sample = item.observation.header.sample;
    assert_eq!(sample.source.market_family, MarketFamily::UsdM);
    assert_eq!(sample.source.route, SourceRoute::CurrentOpenInterest);
    assert_eq!(sample.source.pair.as_str(), "BTCUSDT");
    assert_eq!(sample.source.source_generation, 7);
    assert_eq!(sample.source.settings_revision, settings.revision());
    assert_eq!(sample.source.settings_fingerprint, settings.fingerprint());
    assert_eq!(
        (
            sample.provider_sequence,
            sample.event_time_us,
            sample.receive_time_us
        ),
        (17, 1_000, 1_005)
    );
    assert!(
        item.observation
            .header
            .limitations
            .contains(LimitationCode::ProviderUnitNotExplicit)
    );
    assert_eq!(
        item.observation.payload,
        ObservationPayload::CurrentOpenInterest {
            open_interest_base: 42.5,
            requested_cadence_us: settings.candidate().open_interest_poll_us,
            observed_cadence_us: Some(settings.candidate().open_interest_poll_us + 7),
            rate_limited: false,
        }
    );
}

#[test]
fn zero_current_oi_is_valid_but_invalid_companion_values_fail_closed() {
    let settings = settings();
    assert!(
        map_accepted_event_with_open_interest_generation(
            &event(&settings, "BTCUSDT", 0.0),
            &settings,
            1,
        )
        .is_some()
    );
    for invalid in [-1.0, f64::NAN, f64::INFINITY] {
        assert!(
            map_accepted_event_with_open_interest_generation(
                &event(&settings, "BTCUSDT", invalid),
                &settings,
                1,
            )
            .is_none()
        );
    }
    assert!(
        map_accepted_event_with_open_interest_generation(
            &event(&settings, "ETHUSDT", 1.0),
            &settings,
            1,
        )
        .is_none()
    );
    assert!(
        map_accepted_event_with_open_interest_generation(
            &event(&settings, "BTCUSDT", 1.0),
            &settings,
            0,
        )
        .is_none()
    );
}

#[test]
fn invalid_cadence_is_rejected_only_by_the_companion_bridge() {
    let settings = settings();
    let mut invalid = event(&settings, "BTCUSDT", 1.0);
    if let MarketEvent::OpenInterest(sample) = &mut invalid {
        sample.requested_cadence_us = 0;
    }
    assert!(map_accepted_event_with_open_interest_generation(&invalid, &settings, 1).is_none());
    if let MarketEvent::OpenInterest(sample) = &mut invalid {
        sample.requested_cadence_us = settings.candidate().open_interest_poll_us;
        sample.observed_cadence_us = Some(0);
    }
    assert!(map_accepted_event_with_open_interest_generation(&invalid, &settings, 1).is_none());
}

#[test]
fn historical_rows_map_as_late_dataset_only_facts_without_online_substitution() {
    let settings = settings();
    let row = v2_market_data_binance::HistoricalOpenInterestRow {
        symbol: "BTCUSDT".to_owned(),
        period: "5m".to_owned(),
        open_interest_compatibility_base: 2.5,
        provider_reported_value: 100.0,
        period_end_us: 1_000,
        request_started_us: 1_050,
        received_at_us: 1_100,
        source_revision: settings.revision(),
        source_fingerprint: settings.fingerprint(),
        sampler_generation: 4,
        request_sequence: 7,
    };

    let observation = map_historical_open_interest(&row, &settings).expect("history row");

    assert_eq!(
        observation.header.family,
        ObservationFamily::HistoricalOpenInterest
    );
    assert_eq!(
        observation.header.sample.source.route,
        SourceRoute::HistoricalOpenInterest
    );
    assert!(
        observation
            .header
            .limitations
            .contains(LimitationCode::DatasetOnly)
    );
    assert!(
        observation
            .header
            .limitations
            .contains(LimitationCode::LateArrival)
    );
    assert!(
        observation
            .header
            .limitations
            .contains(LimitationCode::ProviderUnitNotExplicit)
    );
    assert!(matches!(
        observation.payload,
        ObservationPayload::HistoricalOpenInterest {
            open_interest_compatibility_base: 2.5,
            provider_reported_value: 100.0,
            late_by_us: 100,
            ..
        }
    ));
}

#[test]
fn historical_rows_reject_wrong_settings_or_provider_period() {
    let settings = settings();
    let mut row = v2_market_data_binance::HistoricalOpenInterestRow {
        symbol: "ETHUSDT".to_owned(),
        period: "5m".to_owned(),
        open_interest_compatibility_base: 1.0,
        provider_reported_value: 1.0,
        period_end_us: 1,
        request_started_us: 1,
        received_at_us: 2,
        source_revision: settings.revision(),
        source_fingerprint: settings.fingerprint(),
        sampler_generation: 1,
        request_sequence: 1,
    };
    assert!(map_historical_open_interest(&row, &settings).is_none());
    row.symbol = "BTCUSDT".to_owned();
    row.period = "15m".to_owned();
    assert!(map_historical_open_interest(&row, &settings).is_none());
}

#[test]
fn current_quality_is_typed_metadata_with_persistable_request_latency() {
    let settings = settings();
    let status = v2_market_data_binance::OpenInterestStatus {
        samples: 20,
        drops: 2,
        rate_limits: 1,
        failures: 0,
        last_sample_us: 999,
        last_observed_cadence_us: Some(5_000_000),
        backoff_us: 50_000,
        unavailable_reason: None,
        channel_capacity: 16,
        channel_depth: 2,
        channel_high_water: 4,
        request_latency: v2_runtime_core::LatencyDistribution {
            current_us: Some(900),
            count: 21,
            capacity: 64,
            p50_us: Some(500),
            p95_us: Some(800),
            p99_us: Some(900),
            max_us: Some(1_000),
            readiness: v2_runtime_core::LatencyReadiness::Ready,
            rejected_samples: 0,
        },
    };

    let observation =
        map_current_quality(&status, &settings, 3, 7, 1_000).expect("valid current OI quality");

    assert_eq!(observation.header.data_class, DataClass::QualityMetadata);
    assert_eq!(
        observation.header.family,
        ObservationFamily::CurrentOpenInterest
    );
    assert!(
        observation
            .header
            .limitations
            .contains(LimitationCode::AdmissionLoss)
    );
    assert!(
        observation
            .header
            .limitations
            .contains(LimitationCode::RateLimited)
    );
    let ObservationPayload::OpenInterestSourceQuality(quality) = observation.payload else {
        panic!("quality payload expected")
    };
    assert_eq!(quality.request_latency.p95_us, Some(800));
    assert_eq!(quality.queue_capacity, 16);
    assert_eq!(quality.dropped_outputs, 2);
    assert!(quality.is_semantically_valid());
}

#[test]
fn current_quality_survives_the_bounded_latency_window_after_512_requests() {
    let settings = settings();
    let status = v2_market_data_binance::OpenInterestStatus {
        samples: 513,
        drops: 0,
        rate_limits: 0,
        failures: 0,
        last_sample_us: 999,
        last_observed_cadence_us: Some(5_000_000),
        backoff_us: 0,
        unavailable_reason: None,
        channel_capacity: 16,
        channel_depth: 0,
        channel_high_water: 1,
        request_latency: v2_runtime_core::LatencyDistribution {
            current_us: Some(900),
            count: 512,
            capacity: 512,
            p50_us: Some(500),
            p95_us: Some(800),
            p99_us: Some(900),
            max_us: Some(1_000),
            readiness: v2_runtime_core::LatencyReadiness::Ready,
            rejected_samples: 0,
        },
    };

    let observation = map_current_quality(&status, &settings, 3, 7, 1_000)
        .expect("bounded latency retention must not suppress total request quality");
    let ObservationPayload::OpenInterestSourceQuality(quality) = observation.payload else {
        panic!("quality payload expected")
    };
    assert_eq!(quality.requests, 513);
    assert_eq!(quality.request_latency.count, 512);
    assert!(quality.is_semantically_valid());
}

#[test]
fn historical_quality_keeps_recovered_rate_limit_and_emits_nothing_when_disabled() {
    let port = SettingsPort::new();
    let mut candidate = SettingsCandidate::minimal("BTCUSDT");
    candidate
        .observation_policy
        .historical_open_interest_sampler = true;
    let settings = port.apply(candidate).expect("history settings");
    let worker = v2_market_data_binance::SampledWorkerStatus {
        family: "historical_open_interest",
        state: v2_market_data_binance::SampledWorkerState::Healthy,
        reason: v2_market_data_binance::SampledWorkerReason::None,
        source_revision: settings.revision(),
        source_fingerprint: settings.fingerprint(),
        sampler_generation: 2,
        request_sequence: 3,
        requests: 3,
        provider_weight: 0,
        rate_limits: 1,
        queue_depth: 0,
        queue_high_water: 1,
        dropped_outputs: 0,
        backoff_us: 0,
        unavailable_reason: None,
    };
    let status = HistorySupervisorStatus {
        enabled: true,
        generation: 2,
        start_failed: false,
        settings: Some(settings.clone()),
        worker: Some(v2_market_data_binance::HistoricalOpenInterestStatus {
            worker,
            dropped_rows: 0,
            queue_capacity: 32,
        }),
        requests: 3,
        rate_limits: 1,
        dropped_rows: 0,
        retirement: Default::default(),
    };

    let observation =
        map_history_quality(&status, &settings, 7, 1_000).expect("recovered history quality");
    let ObservationPayload::OpenInterestSourceQuality(quality) = observation.payload else {
        panic!("quality payload expected")
    };
    assert_eq!(quality.availability, ObservationAvailability::Partial);
    assert!(quality.limitations.contains(LimitationCode::RateLimited));
    assert!(quality.is_semantically_valid());

    let disabled_port = SettingsPort::new();
    let disabled_settings = disabled_port
        .apply(SettingsCandidate::minimal("BTCUSDT"))
        .expect("disabled history settings");
    let disabled = HistorySupervisorStatus {
        enabled: false,
        generation: 2,
        start_failed: false,
        settings: Some(disabled_settings.clone()),
        worker: None,
        requests: 0,
        rate_limits: 0,
        dropped_rows: 0,
        retirement: Default::default(),
    };
    assert!(map_history_quality(&disabled, &disabled_settings, 8, 1_001).is_none());
}

#[test]
fn historical_failure_after_start_is_unavailable_not_start_failed() {
    let port = SettingsPort::new();
    let mut candidate = SettingsCandidate::minimal("BTCUSDT");
    candidate
        .observation_policy
        .historical_open_interest_sampler = true;
    let settings = port.apply(candidate).expect("history settings");
    let status = HistorySupervisorStatus {
        enabled: true,
        generation: 2,
        start_failed: false,
        settings: Some(settings.clone()),
        worker: Some(v2_market_data_binance::HistoricalOpenInterestStatus {
            worker: v2_market_data_binance::SampledWorkerStatus {
                family: "historical_open_interest",
                state: v2_market_data_binance::SampledWorkerState::Unavailable,
                reason: v2_market_data_binance::SampledWorkerReason::Transport,
                source_revision: settings.revision(),
                source_fingerprint: settings.fingerprint(),
                sampler_generation: 2,
                request_sequence: 1,
                requests: 1,
                provider_weight: 0,
                rate_limits: 0,
                queue_depth: 0,
                queue_high_water: 1,
                dropped_outputs: 0,
                backoff_us: 1_000,
                unavailable_reason: Some("transport failed".to_owned()),
            },
            dropped_rows: 0,
            queue_capacity: 32,
        }),
        requests: 1,
        rate_limits: 0,
        dropped_rows: 0,
        retirement: Default::default(),
    };

    let observation =
        map_history_quality(&status, &settings, 8, 1_001).expect("post-start failure quality");
    let ObservationPayload::OpenInterestSourceQuality(quality) = observation.payload else {
        panic!("quality payload expected")
    };
    assert_eq!(quality.availability, ObservationAvailability::Unavailable);
    assert!(
        quality
            .limitations
            .contains(LimitationCode::SourceUnavailable)
    );
    assert!(
        !quality
            .limitations
            .contains(LimitationCode::SourceStartFailed)
    );
    assert!(quality.is_semantically_valid());
}

#[test]
fn cumulative_history_quality_replays_the_same_totals_after_generation_restart() {
    let mut candidate = SettingsCandidate::minimal("BTCUSDT");
    candidate
        .observation_policy
        .historical_open_interest_sampler = true;
    let settings = SettingsPort::new().apply(candidate).unwrap();
    let worker = v2_market_data_binance::SampledWorkerStatus {
        family: "historical_open_interest",
        state: v2_market_data_binance::SampledWorkerState::Healthy,
        reason: v2_market_data_binance::SampledWorkerReason::None,
        source_revision: settings.revision(),
        source_fingerprint: settings.fingerprint(),
        sampler_generation: 2,
        request_sequence: 5,
        requests: 5,
        provider_weight: 0,
        rate_limits: 1,
        queue_depth: 0,
        queue_high_water: 1,
        dropped_outputs: 0,
        backoff_us: 0,
        unavailable_reason: None,
    };
    let status = HistorySupervisorStatus {
        enabled: true,
        generation: 2,
        start_failed: false,
        settings: Some(settings.clone()),
        worker: Some(v2_market_data_binance::HistoricalOpenInterestStatus {
            worker,
            dropped_rows: 2,
            queue_capacity: 32,
        }),
        requests: 105,
        rate_limits: 4,
        dropped_rows: 6,
        retirement: Default::default(),
    };
    let observation = map_history_quality(&status, &settings, 9, 1_000).unwrap();
    let ObservationPayload::OpenInterestSourceQuality(quality) = observation.payload else {
        panic!("quality payload")
    };
    let mut live = HistoricalOpenInterestDatasetStatus::disabled();
    assert!(live.apply_source_quality(quality));
    live.recorder_state = HistoricalRecorderState::Ready;
    live = live.transitioned();
    let record = v2_market_dataset::ObservationRecord::with_open_interest(
        observation,
        Box::<[v2_market_observation::MetricSnapshot]>::default(),
        v2_market_dataset::OpenInterestRecordContext {
            outcome: v2_market_observation::OpenInterestApplyOutcome::Ignored,
            freshness_us: 5_000_000,
            max_join_skew_us: 100_000,
            metric_window_us: 1_000_000,
            relative_inputs: None,
            marked_inputs: None,
        },
    );
    let replayed = v2_market_dataset::replay_open_interest_records_at(&[record], 1_000)
        .unwrap()
        .unwrap();

    assert_eq!(
        (
            replayed.history.requests,
            replayed.history.rate_limits,
            replayed.history.source_dropped_rows
        ),
        (live.requests, live.rate_limits, live.source_dropped_rows)
    );
}

#[test]
fn current_start_failure_has_closed_quality_semantics_without_a_fake_request() {
    let settings = settings();
    let observation =
        map_current_start_failure_quality(&settings, 0, 1, 1_000).expect("start failure quality");
    let ObservationPayload::OpenInterestSourceQuality(quality) = observation.payload else {
        panic!("quality payload expected")
    };
    assert_eq!(quality.requests, 0);
    assert_eq!(quality.request_latency.count, 0);
    assert_eq!(quality.failures, 1);
    assert_eq!(quality.availability, ObservationAvailability::Unavailable);
    assert!(
        quality
            .limitations
            .contains(LimitationCode::SourceStartFailed)
    );
    assert!(quality.is_semantically_valid());
}

#[test]
fn generation_counter_stamps_mapped_companions_monotonically() {
    let pipeline = ObservationPipeline::new();
    let settings = settings();

    let first_generation = pipeline
        .advance_current_open_interest_generation()
        .expect("first successful poller generation");
    let second_generation = pipeline
        .advance_current_open_interest_generation()
        .expect("recreated poller generation");

    assert_eq!((first_generation, second_generation), (1, 2));
    let first = map_accepted_event_with_open_interest_generation(
        &event(&settings, "BTCUSDT", 1.0),
        &settings,
        first_generation,
    )
    .expect("first companion");
    let second = map_accepted_event_with_open_interest_generation(
        &event(&settings, "BTCUSDT", 2.0),
        &settings,
        second_generation,
    )
    .expect("second companion");
    assert_eq!(first.observation.header.sample.source.source_generation, 1);
    assert_eq!(second.observation.header.sample.source.source_generation, 2);
}
