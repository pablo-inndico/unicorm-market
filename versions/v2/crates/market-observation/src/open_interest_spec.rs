use crate::{
    DataClass, FormulaId, HistoricalOpenInterestDatasetStatus, HistoricalOpenInterestPeriod,
    HistoricalRecorderState, IdentityProvenance, LimitationCode, LimitationSet, MarketFamily,
    MetricId, Observation, ObservationAvailability, ObservationFamily, ObservationHeader,
    ObservationPayload, OpenInterestApplyOutcome, OpenInterestLatencyQuality, OpenInterestPolicy,
    OpenInterestReducer, OpenInterestSourceQuality, PairIdentity, ProviderReportedValueUnit,
    ProviderSampleIdentity, SourceIdentity, SourceRoute, VenueId,
};
use v2_runtime_core::MeasurementUnit;

fn identity(
    route: SourceRoute,
    generation: u64,
    sequence: u64,
    time: u64,
) -> ProviderSampleIdentity {
    ProviderSampleIdentity::new(
        SourceIdentity::new(
            VenueId::Binance,
            MarketFamily::UsdM,
            PairIdentity::new("BTCUSDT").unwrap(),
            route,
            IdentityProvenance::CompatibilityRoute,
            generation,
            7,
            11,
        ),
        sequence,
        time,
        time + 5,
    )
    .unwrap()
}

#[test]
fn historical_dataset_transition_requires_durable_rows_and_stales_at_equality() {
    let mut status = HistoricalOpenInterestDatasetStatus::disabled();
    status.enabled = true;
    status.recorder_state = HistoricalRecorderState::Ready;
    status.source_availability = ObservationAvailability::Authoritative;
    status.source_limitations = LimitationSet::from_codes([LimitationCode::DatasetOnly]);
    status = status.transitioned();
    assert_eq!(status.availability, ObservationAvailability::Warming);

    status.persisted_rows = 1;
    status.last_receive_time_us = 1;
    status.age_us = 599_999_999;
    status = status.transitioned();
    assert_eq!(status.availability, ObservationAvailability::Authoritative);

    status.age_us = 600_000_000;
    status = status.transitioned();
    assert_eq!(status.availability, ObservationAvailability::Stale);
    assert!(status.limitations.contains(LimitationCode::StaleInput));
}

#[test]
fn recorder_saturation_is_unavailable_and_does_not_hide_source_quality() {
    let mut status = HistoricalOpenInterestDatasetStatus::disabled();
    status.enabled = true;
    status.persisted_rows = 4;
    status.recorder_state = HistoricalRecorderState::RecorderSaturated;
    status.source_availability = ObservationAvailability::Partial;
    status.source_limitations =
        LimitationSet::from_codes([LimitationCode::DatasetOnly, LimitationCode::RateLimited]);
    status = status.transitioned();

    assert_eq!(status.availability, ObservationAvailability::Unavailable);
    assert!(
        status
            .limitations
            .contains(LimitationCode::RecorderSaturated)
    );
    assert!(status.limitations.contains(LimitationCode::RateLimited));
}

fn historical_identity(sequence: u64, time: u64) -> ProviderSampleIdentity {
    ProviderSampleIdentity::new(
        SourceIdentity::new(
            VenueId::Binance,
            MarketFamily::UsdM,
            PairIdentity::new("BTCUSDT").unwrap(),
            SourceRoute::HistoricalOpenInterest,
            IdentityProvenance::PayloadVerified,
            1,
            7,
            11,
        ),
        sequence,
        time,
        time + 5,
    )
    .unwrap()
}

fn start_failure_quality(family: ObservationFamily) -> OpenInterestSourceQuality {
    let (identity, limitations) = match family {
        ObservationFamily::CurrentOpenInterest => (
            identity(SourceRoute::CurrentOpenInterest, 1, 1, 1_000),
            LimitationSet::from_codes([
                LimitationCode::SourceStartFailed,
                LimitationCode::SourceUnavailable,
            ]),
        ),
        ObservationFamily::HistoricalOpenInterest => (
            historical_identity(1, 1_000),
            LimitationSet::from_codes([
                LimitationCode::DatasetOnly,
                LimitationCode::SourceStartFailed,
            ]),
        ),
        _ => unreachable!("test helper supports only open-interest families"),
    };
    OpenInterestSourceQuality {
        family,
        identity,
        samples: 0,
        requests: 0,
        rate_limits: 0,
        failures: 1,
        queue_capacity: 0,
        queue_depth: 0,
        queue_high_water: 0,
        dropped_outputs: 0,
        backoff_us: 0,
        observed_cadence_us: None,
        request_latency: OpenInterestLatencyQuality::default(),
        availability: ObservationAvailability::Unavailable,
        limitations,
    }
}

fn current(generation: u64, sequence: u64, time: u64, value: f64) -> crate::TypedObservation {
    let sample = identity(SourceRoute::CurrentOpenInterest, generation, sequence, time);
    Observation::new(
        ObservationHeader::new(
            DataClass::ProviderAggregateSample,
            ObservationFamily::CurrentOpenInterest,
            sample,
            [LimitationCode::ProviderUnitNotExplicit],
        ),
        ObservationPayload::CurrentOpenInterest {
            open_interest_base: value,
            requested_cadence_us: 5_000_000,
            observed_cadence_us: Some(5_000_000),
            rate_limited: false,
        },
    )
}

fn mark(sequence: u64, time: u64, value: f64) -> crate::TypedObservation {
    let sample = identity(SourceRoute::MarkPrice, 1, sequence, time);
    Observation::new(
        ObservationHeader::new(
            DataClass::ProviderAggregateSample,
            ObservationFamily::ReferencePrice,
            sample,
            [],
        ),
        ObservationPayload::ReferencePrice {
            mark_price: value,
            index_price: None,
            estimated_settle_price: None,
            funding_rate: None,
            next_funding_time_us: None,
        },
    )
}

fn reducer() -> OpenInterestReducer {
    OpenInterestReducer::new(OpenInterestPolicy {
        freshness_us: 15_000_000,
        max_join_skew_us: 1_000_000,
        metric_window_us: 5_000_000,
    })
    .unwrap()
}

#[test]
fn relative_change_accepts_the_formula_specific_domain_above_one() {
    let mut reducer = reducer();
    assert_eq!(
        reducer.apply(current(1, 1, 1_000, 10.0), 1_005),
        OpenInterestApplyOutcome::Applied
    );
    assert_eq!(
        reducer.snapshot().relative_change.availability,
        ObservationAvailability::Warming
    );
    assert_eq!(
        reducer.apply(current(1, 2, 2_000, 30.0), 2_005),
        OpenInterestApplyOutcome::Applied
    );
    let metric = reducer.snapshot().relative_change;
    assert_eq!(metric.identity.metric, MetricId::OpenInterestChange);
    assert_eq!(metric.identity.formula, FormulaId::OpenInterestChangeV1);
    assert_eq!(metric.identity.unit, MeasurementUnit::Ratio);
    assert_eq!(metric.value, Some(2.0));
    assert_eq!(metric.availability, ObservationAvailability::Authoritative);
}

#[test]
fn relative_change_accepts_minus_one_and_rejects_a_zero_predecessor() {
    let mut decrease = reducer();
    decrease.apply(current(1, 1, 1_000, 10.0), 1_005);
    decrease.apply(current(1, 2, 2_000, 0.0), 2_005);
    assert_eq!(decrease.snapshot().relative_change.value, Some(-1.0));

    let mut zero = reducer();
    zero.apply(current(1, 1, 1_000, 0.0), 1_005);
    zero.apply(current(1, 2, 2_000, 1.0), 2_005);
    let metric = zero.snapshot().relative_change;
    assert_eq!(metric.value, None);
    assert_eq!(metric.availability, ObservationAvailability::Unavailable);
    assert!(metric.limitations.contains(LimitationCode::ZeroDenominator));
}

#[test]
fn new_generation_resets_the_predecessor_and_old_or_duplicate_inputs_are_rejected() {
    let mut reducer = reducer();
    reducer.apply(current(1, 1, 1_000, 10.0), 1_005);
    assert_eq!(
        reducer.apply(current(2, 1, 2_000, 20.0), 2_005),
        OpenInterestApplyOutcome::ResetGeneration
    );
    assert_eq!(reducer.snapshot().relative_change.value, None);
    assert_eq!(
        reducer.apply(current(1, 2, 3_000, 30.0), 3_005),
        OpenInterestApplyOutcome::RejectedGeneration
    );
    assert_eq!(
        reducer.apply(current(2, 1, 2_000, 20.0), 3_005),
        OpenInterestApplyOutcome::RejectedOrder
    );
}

#[test]
fn marked_quote_amount_requires_a_causal_compatible_fresh_mark() {
    let mut reducer = reducer();
    reducer.apply(mark(1, 1_000, 100.0), 1_005);
    reducer.apply(current(1, 1, 1_500, 2.5), 1_505);
    let snapshot = reducer.snapshot();
    assert_eq!(snapshot.marked_quote_amount.value, Some(250.0));
    assert_eq!(
        snapshot.marked_quote_amount.identity.unit,
        MeasurementUnit::QuoteAmount
    );
    assert_eq!(
        snapshot.marked_inputs.expect("marked inputs").mark,
        Some(identity(SourceRoute::MarkPrice, 1, 1, 1_000))
    );
}

#[test]
fn relative_change_covers_plus_one_and_non_finite_arithmetic_without_fallback() {
    let mut doubled = reducer();
    doubled.apply(current(1, 1, 1_000, 10.0), 1_005);
    doubled.apply(current(1, 2, 2_000, 20.0), 2_005);
    assert_eq!(doubled.snapshot().relative_change.value, Some(1.0));

    let mut overflow = reducer();
    overflow.apply(current(1, 1, 1_000, f64::MIN_POSITIVE), 1_005);
    overflow.apply(current(1, 2, 2_000, f64::MAX), 2_005);
    let metric = overflow.snapshot().relative_change;
    assert_eq!(metric.value, None);
    assert_eq!(metric.availability, ObservationAvailability::Unavailable);
    assert!(
        metric
            .limitations
            .contains(LimitationCode::ArithmeticOverflow)
    );

    for invalid in [f64::NAN, f64::INFINITY] {
        let mut invalid_value = reducer();
        assert_eq!(
            invalid_value.apply(current(1, 1, 1_000, invalid), 1_005),
            OpenInterestApplyOutcome::RejectedValue
        );
    }
}

#[test]
fn late_and_incompatible_current_inputs_cannot_replace_online_state() {
    let mut owner = reducer();
    owner.apply(current(1, 1, 1_000, 10.0), 1_005);

    assert_eq!(
        owner.apply(current(1, 2, 2_000, 20.0), 1_999),
        OpenInterestApplyOutcome::RejectedIdentity
    );
    let mut incompatible = current(1, 2, 2_000, 20.0);
    incompatible.header.sample.source.pair = PairIdentity::new("ETHUSDT").unwrap();
    assert_eq!(
        owner.apply(incompatible, 2_005),
        OpenInterestApplyOutcome::RejectedIdentity
    );
    assert_eq!(owner.snapshot().current.unwrap().open_interest_base, 10.0);
}

#[test]
fn provider_reported_history_never_becomes_v2_marked_quote_amount() {
    let mut owner = reducer();
    owner.apply(mark(1, 1_000, 100.0), 1_005);
    owner.apply(current(1, 1, 1_500, 2.5), 1_505);
    let mut historical_identity = identity(SourceRoute::HistoricalOpenInterest, 1, 7, 1_600);
    historical_identity.source.provenance = IdentityProvenance::PayloadVerified;
    let historical = Observation::new(
        ObservationHeader::new(
            DataClass::ProviderAggregateSample,
            ObservationFamily::HistoricalOpenInterest,
            historical_identity,
            [
                LimitationCode::ProviderUnitNotExplicit,
                LimitationCode::DatasetOnly,
            ],
        ),
        ObservationPayload::HistoricalOpenInterest {
            open_interest_compatibility_base: 999.0,
            provider_reported_value: 123_456.0,
            provider_value_unit: ProviderReportedValueUnit::Unspecified,
            period: HistoricalOpenInterestPeriod::FiveMinutes,
            request_started_us: 1_550,
            request_sequence: 7,
            late_by_us: 5,
        },
    );

    assert_eq!(
        owner.apply(historical, 1_605),
        OpenInterestApplyOutcome::Ignored
    );
    let metric = owner.snapshot().marked_quote_amount;
    assert_eq!(metric.value, Some(250.0));
    assert_eq!(
        metric.identity.formula,
        FormulaId::OpenInterestMarkedQuoteAmountV1
    );
    assert_eq!(metric.identity.unit, MeasurementUnit::QuoteAmount);
}

#[test]
fn source_quality_rejects_contradictory_availability_counters_and_limitations() {
    let current_identity = identity(SourceRoute::CurrentOpenInterest, 1, 1, 1_000);
    let mut quality = OpenInterestSourceQuality {
        family: ObservationFamily::CurrentOpenInterest,
        identity: current_identity,
        samples: 1,
        requests: 1,
        rate_limits: 0,
        failures: 0,
        queue_capacity: 16,
        queue_depth: 0,
        queue_high_water: 1,
        dropped_outputs: 0,
        backoff_us: 0,
        observed_cadence_us: Some(5_000_000),
        request_latency: OpenInterestLatencyQuality {
            current_us: Some(10),
            count: 1,
            p50_us: Some(10),
            p95_us: Some(10),
            p99_us: Some(10),
            max_us: Some(10),
            rejected_samples: 0,
        },
        availability: ObservationAvailability::Authoritative,
        limitations: LimitationSet::default(),
    };
    assert!(quality.is_semantically_valid());

    quality.limitations = LimitationSet::from_codes([LimitationCode::SourceUnavailable]);
    assert!(!quality.is_semantically_valid());
    quality.availability = ObservationAvailability::Unavailable;
    assert!(!quality.is_semantically_valid());

    quality.failures = 1;
    quality.requests = 2;
    quality.request_latency.count = 2;
    assert!(quality.is_semantically_valid());
    quality.availability = ObservationAvailability::Authoritative;
    assert!(!quality.is_semantically_valid());

    quality.availability = ObservationAvailability::Partial;
    quality.failures = 0;
    quality.requests = 1;
    quality.request_latency.count = 1;
    quality.limitations = LimitationSet::from_codes([LimitationCode::AdmissionLoss]);
    assert!(!quality.is_semantically_valid());

    quality.rate_limits = 2;
    quality.availability = ObservationAvailability::Partial;
    quality.limitations = LimitationSet::from_codes([LimitationCode::RateLimited]);
    assert!(
        !quality.is_semantically_valid(),
        "rate limits cannot exceed completed requests"
    );

    let mut historical = OpenInterestSourceQuality {
        family: ObservationFamily::HistoricalOpenInterest,
        identity: historical_identity(1, 1_000),
        samples: 0,
        requests: 0,
        rate_limits: 0,
        failures: 0,
        queue_capacity: 32,
        queue_depth: 0,
        queue_high_water: 0,
        dropped_outputs: 0,
        backoff_us: 0,
        observed_cadence_us: None,
        request_latency: OpenInterestLatencyQuality::default(),
        availability: ObservationAvailability::Warming,
        limitations: LimitationSet::from_codes([LimitationCode::DatasetOnly]),
    };
    assert!(historical.is_semantically_valid());
    historical.availability = ObservationAvailability::Authoritative;
    assert!(
        !historical.is_semantically_valid(),
        "authoritative history requires at least one completed request"
    );
    historical.requests = 1;
    assert!(historical.is_semantically_valid());
    historical.rate_limits = 99;
    assert!(
        !historical.is_semantically_valid(),
        "historical rate limits cannot exist without requests"
    );
    historical.rate_limits = 0;
    historical.failures = 1;
    assert!(
        !historical.is_semantically_valid(),
        "authoritative history cannot carry a failure"
    );
}

#[test]
fn historical_quality_cannot_hide_rate_limits_or_invent_latency() {
    let mut quality = OpenInterestSourceQuality {
        family: ObservationFamily::HistoricalOpenInterest,
        identity: historical_identity(1, 1_000),
        samples: 0,
        requests: 1,
        rate_limits: 1,
        failures: 0,
        queue_capacity: 32,
        queue_depth: 0,
        queue_high_water: 0,
        dropped_outputs: 0,
        backoff_us: 0,
        observed_cadence_us: None,
        request_latency: OpenInterestLatencyQuality::default(),
        availability: ObservationAvailability::Authoritative,
        limitations: LimitationSet::from_codes([LimitationCode::DatasetOnly]),
    };
    assert!(
        !quality.is_semantically_valid(),
        "a historical rate limit must be visible in limitations and availability"
    );

    quality.rate_limits = 0;
    quality.request_latency = OpenInterestLatencyQuality {
        current_us: Some(10),
        count: 1,
        p50_us: Some(10),
        p95_us: Some(10),
        p99_us: Some(10),
        max_us: Some(10),
        rejected_samples: 0,
    };
    assert!(
        !quality.is_semantically_valid(),
        "historical quality cannot claim latency that its source does not measure"
    );
}

#[test]
fn start_failure_quality_accepts_only_the_exact_pre_request_state() {
    for family in [
        ObservationFamily::CurrentOpenInterest,
        ObservationFamily::HistoricalOpenInterest,
    ] {
        let baseline = start_failure_quality(family);
        assert!(baseline.is_semantically_valid());

        let mut corrupted = baseline;
        corrupted.backoff_us = 1;
        assert!(!corrupted.is_semantically_valid());

        let mut corrupted = baseline;
        corrupted.observed_cadence_us = Some(1);
        assert!(!corrupted.is_semantically_valid());

        let mut corrupted = baseline;
        corrupted.queue_capacity = 1;
        assert!(!corrupted.is_semantically_valid());
    }
}

#[test]
fn ordinary_current_quality_requires_real_queue_and_positive_cadence() {
    let mut quality = OpenInterestSourceQuality {
        family: ObservationFamily::CurrentOpenInterest,
        identity: identity(SourceRoute::CurrentOpenInterest, 1, 1, 1_000),
        samples: 1,
        requests: 1,
        rate_limits: 0,
        failures: 0,
        queue_capacity: 0,
        queue_depth: 0,
        queue_high_water: 0,
        dropped_outputs: 0,
        backoff_us: 0,
        observed_cadence_us: Some(1),
        request_latency: OpenInterestLatencyQuality {
            current_us: Some(10),
            count: 1,
            p50_us: Some(10),
            p95_us: Some(10),
            p99_us: Some(10),
            max_us: Some(10),
            rejected_samples: 0,
        },
        availability: ObservationAvailability::Authoritative,
        limitations: LimitationSet::default(),
    };
    assert!(!quality.is_semantically_valid());

    quality.queue_capacity = 16;
    quality.observed_cadence_us = Some(0);
    assert!(!quality.is_semantically_valid());

    quality.observed_cadence_us = Some(1);
    quality.queue_high_water = 1;
    quality.samples = 513;
    quality.requests = 513;
    quality.request_latency.count = 513;
    assert!(!quality.is_semantically_valid());

    quality.samples = 0;
    quality.requests = 0;
    quality.request_latency = OpenInterestLatencyQuality::default();
    assert!(!quality.is_semantically_valid());

    quality.samples = 2;
    quality.requests = 2;
    quality.observed_cadence_us = None;
    quality.request_latency = OpenInterestLatencyQuality {
        current_us: Some(10),
        count: 2,
        p50_us: Some(10),
        p95_us: Some(10),
        p99_us: Some(10),
        max_us: Some(10),
        rejected_samples: 0,
    };
    assert!(!quality.is_semantically_valid());

    quality.samples = 1;
    quality.requests = 1;
    quality.observed_cadence_us = None;
    quality.queue_high_water = 0;
    quality.request_latency.count = 1;
    assert!(!quality.is_semantically_valid());
}
