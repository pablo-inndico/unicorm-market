use v2_market_observation::{
    DataClass, FormulaId, HistoricalOpenInterestPeriod, IdentityProvenance, LimitationCode,
    MarketFamily, MetricId, MetricIdentity, MetricSnapshot, Observation, ObservationAvailability,
    ObservationFamily, ObservationHeader, ObservationPayload, OpenInterestApplyOutcome,
    OpenInterestLatencyQuality, OpenInterestMetricInputs, OpenInterestSourceQuality, PairIdentity,
    ProviderReportedValueUnit, ProviderSampleIdentity, SourceIdentity, SourceRoute, VenueId,
};
use v2_runtime_core::MeasurementUnit;

use crate::{ObservationRecord, OpenInterestRecordContext};

fn ignored_context() -> OpenInterestRecordContext {
    OpenInterestRecordContext {
        outcome: OpenInterestApplyOutcome::Ignored,
        freshness_us: 5_000_000,
        max_join_skew_us: 100_000,
        metric_window_us: 1_000_000,
        relative_inputs: None,
        marked_inputs: None,
    }
}

fn sample(sequence: u64, receive_time_us: u64) -> ProviderSampleIdentity {
    ProviderSampleIdentity::new(
        SourceIdentity::new(
            VenueId::Binance,
            MarketFamily::UsdM,
            PairIdentity::new("BTCUSDT").expect("pair"),
            SourceRoute::CurrentOpenInterest,
            IdentityProvenance::CompatibilityRoute,
            3,
            11,
            13,
        ),
        sequence,
        receive_time_us - 1,
        receive_time_us,
    )
    .expect("sample")
}

fn historical_sample(sequence: u64, receive_time_us: u64) -> ProviderSampleIdentity {
    ProviderSampleIdentity::new(
        SourceIdentity::new(
            VenueId::Binance,
            MarketFamily::UsdM,
            PairIdentity::new("BTCUSDT").expect("pair"),
            SourceRoute::HistoricalOpenInterest,
            IdentityProvenance::PayloadVerified,
            3,
            11,
            13,
        ),
        sequence,
        receive_time_us - 1,
        receive_time_us,
    )
    .expect("historical sample")
}

fn historical_record(sequence: u64, receive_time_us: u64) -> ObservationRecord {
    let identity = historical_sample(sequence, receive_time_us);
    ObservationRecord::with_open_interest(
        Observation::new(
            ObservationHeader::new(
                DataClass::ProviderAggregateSample,
                ObservationFamily::HistoricalOpenInterest,
                identity,
                [
                    LimitationCode::ProviderUnitNotExplicit,
                    LimitationCode::DatasetOnly,
                ],
            ),
            ObservationPayload::HistoricalOpenInterest {
                open_interest_compatibility_base: sequence as f64,
                provider_reported_value: (sequence * 10) as f64,
                provider_value_unit: ProviderReportedValueUnit::Unspecified,
                period: HistoricalOpenInterestPeriod::FiveMinutes,
                request_started_us: receive_time_us.saturating_sub(10),
                request_sequence: sequence,
                late_by_us: 0,
            },
        ),
        Box::<[MetricSnapshot]>::default(),
        ignored_context(),
    )
}

fn current_observation(
    identity: ProviderSampleIdentity,
) -> v2_market_observation::TypedObservation {
    current_observation_with_value(identity, 3.0)
}

fn current_observation_with_value(
    identity: ProviderSampleIdentity,
    open_interest_base: f64,
) -> v2_market_observation::TypedObservation {
    Observation::new(
        ObservationHeader::new(
            DataClass::ProviderAggregateSample,
            ObservationFamily::CurrentOpenInterest,
            identity,
            [LimitationCode::ProviderUnitNotExplicit],
        ),
        ObservationPayload::CurrentOpenInterest {
            open_interest_base,
            requested_cadence_us: 1_000_000,
            observed_cadence_us: Some(1_000_000),
            rate_limited: false,
        },
    )
}

fn relative_metric(value: f64, observed_at_us: u64) -> MetricSnapshot {
    MetricSnapshot {
        identity: MetricIdentity::new(
            MetricId::OpenInterestChange,
            FormulaId::OpenInterestChangeV1,
            MeasurementUnit::Ratio,
            1_000_000,
        )
        .expect("metric"),
        value: Some(value),
        observed_at_us,
        availability: ObservationAvailability::Authoritative,
        limitations: Default::default(),
    }
}

#[test]
fn open_interest_context_and_growth_above_one_round_trip() {
    let previous = sample(1, 100);
    let current = sample(2, 200);
    let context = OpenInterestRecordContext {
        outcome: OpenInterestApplyOutcome::Applied,
        freshness_us: 5_000_000,
        max_join_skew_us: 100_000,
        metric_window_us: 1_000_000,
        relative_inputs: Some(OpenInterestMetricInputs {
            current,
            previous: Some(previous),
            mark: None,
        }),
        marked_inputs: None,
    };
    let record = ObservationRecord::with_open_interest(
        current_observation(current),
        [relative_metric(2.0, current.receive_time_us)],
        context,
    );

    let bytes = crate::observation::encode_segment(std::slice::from_ref(&record)).expect("encode");
    let decoded = crate::observation::decode_segment(&bytes).expect("decode");

    assert_eq!(decoded, vec![record]);
}

#[test]
fn open_interest_ratio_below_negative_one_is_rejected_without_weakening_other_ratios() {
    let current = sample(2, 200);
    let record = ObservationRecord::with_open_interest(
        current_observation(current),
        [relative_metric(-1.01, current.receive_time_us)],
        OpenInterestRecordContext {
            outcome: OpenInterestApplyOutcome::Applied,
            freshness_us: 5_000_000,
            max_join_skew_us: 100_000,
            metric_window_us: 1_000_000,
            relative_inputs: Some(OpenInterestMetricInputs {
                current,
                previous: Some(sample(1, 100)),
                mark: None,
            }),
            marked_inputs: None,
        },
    );
    assert!(crate::observation::encode_segment(std::slice::from_ref(&record)).is_err());
}

#[test]
fn historical_open_interest_payload_round_trips_with_policy_but_no_online_value() {
    let source = SourceIdentity::new(
        VenueId::Binance,
        MarketFamily::UsdM,
        PairIdentity::new("BTCUSDT").expect("pair"),
        SourceRoute::HistoricalOpenInterest,
        IdentityProvenance::PayloadVerified,
        4,
        11,
        13,
    );
    let identity = ProviderSampleIdentity::new(source, 8, 300, 400).expect("sample");
    let observation = Observation::new(
        ObservationHeader::new(
            DataClass::ProviderAggregateSample,
            ObservationFamily::HistoricalOpenInterest,
            identity,
            [
                LimitationCode::ProviderUnitNotExplicit,
                LimitationCode::DatasetOnly,
                LimitationCode::LateArrival,
            ],
        ),
        ObservationPayload::HistoricalOpenInterest {
            open_interest_compatibility_base: 2.5,
            provider_reported_value: 100.0,
            provider_value_unit: ProviderReportedValueUnit::Unspecified,
            period: HistoricalOpenInterestPeriod::FiveMinutes,
            request_started_us: 350,
            request_sequence: 8,
            late_by_us: 100,
        },
    );
    let record = ObservationRecord::with_open_interest(
        observation,
        Box::<[MetricSnapshot]>::default(),
        ignored_context(),
    );

    let bytes = crate::observation::encode_segment(std::slice::from_ref(&record)).expect("encode");
    assert_eq!(
        crate::observation::decode_segment(&bytes).expect("decode"),
        vec![record.clone()]
    );

    let replayed = crate::replay_open_interest_records(&[record])
        .expect("history-only replay")
        .expect("history-only OI snapshot");
    assert!(replayed.current.is_none());
    assert!(replayed.history.enabled);
    assert_eq!(replayed.history.received_rows, 1);
    assert_eq!(replayed.history.late_rows, 1);
}

#[test]
fn historical_replay_rebuilds_cadence_age_and_exact_stale_boundary() {
    let records = [
        historical_record(1, 100_000_000),
        historical_record(2, 400_000_000),
    ];
    let fresh = crate::replay_open_interest_records_at(&records, 999_999_999)
        .expect("fresh replay")
        .expect("snapshot");
    assert_eq!(fresh.history.observed_cadence_us, Some(300_000_000));
    assert_eq!(fresh.history.age_us, 599_999_999);
    assert_eq!(
        fresh.history.availability,
        ObservationAvailability::Authoritative
    );

    let stale = crate::replay_open_interest_records_at(&records, 1_000_000_000)
        .expect("stale replay")
        .expect("snapshot");
    assert_eq!(stale.history.age_us, 600_000_000);
    assert_eq!(stale.history.availability, ObservationAvailability::Stale);
    assert!(
        stale
            .history
            .limitations
            .contains(LimitationCode::StaleInput)
    );
}

#[test]
fn assessed_replay_rejects_the_first_future_arriving_record() {
    let records = [
        historical_record(1, 100_000_000),
        historical_record(2, 400_000_000),
    ];
    let error = crate::replay_open_interest_records_at(&records, 399_999_999)
        .expect_err("future-arriving evidence must fail closed");
    assert_eq!(
        error.first_divergent_input,
        "open-interest/generation-3/sequence-2"
    );
    assert!(error.reason.contains("after replay assessment time"));
}

#[test]
fn assessed_replay_uses_causal_order_when_future_receive_times_are_equal() {
    let mut first = sample(1, 200);
    first.event_time_us = 190;
    let mut second = sample(2, 200);
    second.event_time_us = 100;
    let records = [
        ObservationRecord::from(current_observation(first)),
        ObservationRecord::from(current_observation(second)),
    ];
    let error = crate::replay_open_interest_records_at(&records, 199)
        .expect_err("equal receive times must use the same causal order as replay");
    assert_eq!(
        error.first_divergent_input,
        "open-interest/generation-3/sequence-2"
    );
}

#[test]
fn assessed_replay_refreshes_current_metrics_at_the_live_freshness_boundary() {
    let policy = v2_market_observation::OpenInterestPolicy {
        freshness_us: 5_000_000,
        max_join_skew_us: 100_000,
        metric_window_us: 1_000_000,
    };
    let mut live = v2_market_observation::OpenInterestReducer::new(policy).expect("reducer");
    let mut records = Vec::new();
    for (identity, value) in [(sample(1, 100), 1.0), (sample(2, 200), 3.0)] {
        if identity.provider_sequence == 2 {
            let mut mark_identity = sample(1, 150);
            mark_identity.source.route = SourceRoute::MarkPrice;
            let mark = Observation::new(
                ObservationHeader::new(
                    DataClass::ProviderAggregateSample,
                    ObservationFamily::ReferencePrice,
                    mark_identity,
                    [],
                ),
                ObservationPayload::ReferencePrice {
                    mark_price: 100.0,
                    index_price: None,
                    estimated_settle_price: None,
                    funding_rate: None,
                    next_funding_time_us: None,
                },
            );
            let _ = live.apply(mark, 150);
            records.push(ObservationRecord::from(mark));
        }
        let observation = current_observation_with_value(identity, value);
        let outcome = live.apply(observation, identity.receive_time_us);
        let snapshot = live.snapshot();
        records.push(ObservationRecord::with_open_interest(
            observation,
            [snapshot.relative_change, snapshot.marked_quote_amount],
            OpenInterestRecordContext {
                outcome,
                freshness_us: policy.freshness_us,
                max_join_skew_us: policy.max_join_skew_us,
                metric_window_us: policy.metric_window_us,
                relative_inputs: snapshot.relative_inputs,
                marked_inputs: snapshot.marked_inputs,
            },
        ));
    }
    for (assessed_at_us, expected) in [
        (200, ObservationAvailability::Authoritative),
        (5_000_200, ObservationAvailability::Authoritative),
        (5_000_201, ObservationAvailability::Stale),
    ] {
        live.refresh(assessed_at_us);
        let replayed = crate::replay_open_interest_records_at(&records, assessed_at_us)
            .expect("assessment replay")
            .expect("current OI snapshot");
        assert_eq!(replayed.relative_change.availability, expected);
        assert_eq!(replayed.relative_change, live.snapshot().relative_change);
        assert_eq!(
            replayed.marked_quote_amount,
            live.snapshot().marked_quote_amount
        );
    }
}

#[test]
fn assessed_replay_rejects_future_disposition_with_its_exact_identity() {
    let audit = crate::observation::HistoricalReplayAudit {
        dispositions: vec![crate::HistoricalOpenInterestDisposition {
            schema_version: 1,
            kind_code: crate::HistoricalOpenInterestDispositionKind::ExactDuplicate as u16,
            pair: "BTCUSDT".to_owned(),
            period: "5m".to_owned(),
            period_end_us: 100,
            open_interest_bits: 1.0_f64.to_bits(),
            provider_value_bits: 10.0_f64.to_bits(),
            source_generation: 7,
            request_sequence: 9,
            source_revision: 11,
            source_fingerprint: 13,
            receive_time_us: 400,
        }],
        ..Default::default()
    };
    let at_boundary = crate::observation::replay_open_interest_records_with_audit_at(
        &[historical_record(1, 100)],
        crate::observation::HistoricalReplayAudit {
            dispositions: audit.dispositions.clone(),
            ..Default::default()
        },
        400,
    )
    .expect("disposition at the assessment boundary is available")
    .expect("snapshot");
    assert_eq!(at_boundary.history.duplicate_rows, 1);
    let error = crate::observation::replay_open_interest_records_with_audit_at(
        &[historical_record(1, 100), historical_record(2, 600)],
        audit,
        399,
    )
    .expect_err("future disposition must not enter as-of replay");
    assert_eq!(
        error.first_divergent_input,
        "open-interest/history-disposition/generation-7/request-9"
    );
    assert!(error.reason.contains("after replay assessment time"));
}

#[test]
fn assessed_replay_rejects_the_earliest_future_audit_loss() {
    let audit = crate::observation::HistoricalReplayAudit {
        losses: vec![
            crate::ObservationLossLineage::legacy(7, 10, 499, 500),
            crate::ObservationLossLineage::legacy(7, 9, 399, 400),
        ],
        ..Default::default()
    };
    let error = crate::observation::replay_open_interest_records_with_audit_at(
        &[historical_record(1, 100)],
        audit,
        399,
    )
    .expect_err("future loss must not enter as-of replay");
    assert_eq!(
        error.first_divergent_input,
        "open-interest/history-loss/generation-7/sequence-9"
    );
    assert!(error.reason.contains("after replay assessment time"));
}

#[test]
fn assessed_replay_rejects_each_untimed_audit_overflow_counter() {
    for counter in 0..5 {
        let audit = || {
            let mut audit = crate::observation::HistoricalReplayAudit::default();
            match counter {
                0 => audit.duplicate_overflow = 1,
                1 => audit.changed_tuple_overflow = 1,
                2 => audit.temporal_regression_overflow = 1,
                3 => audit.settings_mismatch_overflow = 1,
                _ => audit.lineage_overflow = 1,
            }
            audit
        };
        let full = crate::observation::replay_open_interest_records_with_audit(
            &[historical_record(1, 100)],
            audit(),
            100,
        )
        .expect("full capture retains untimed overflow")
        .expect("snapshot");
        assert_eq!(
            [
                full.history.duplicate_rows,
                full.history.changed_tuple_rows,
                full.history.temporal_regression_rows,
                full.history.settings_mismatch_rows,
                full.history.lost_rows,
            ][counter],
            1
        );
        let error = crate::observation::replay_open_interest_records_with_audit_at(
            &[historical_record(1, 100)],
            audit(),
            100,
        )
        .expect_err("untimed overflow cannot prove an as-of snapshot");
        assert_eq!(
            error.first_divergent_input,
            "open-interest/history-audit-overflow"
        );
        assert!(error.reason.contains("assessment time"));
    }
}

#[test]
fn historical_quality_replays_when_current_open_interest_is_disabled() {
    let identity = historical_sample(1, 300);
    let limitations =
        v2_market_observation::LimitationSet::from_codes([LimitationCode::DatasetOnly]);
    let quality = OpenInterestSourceQuality {
        family: ObservationFamily::HistoricalOpenInterest,
        identity,
        samples: 0,
        requests: 1,
        rate_limits: 0,
        failures: 0,
        queue_capacity: 32,
        queue_depth: 0,
        queue_high_water: 1,
        dropped_outputs: 0,
        backoff_us: 0,
        observed_cadence_us: None,
        request_latency: OpenInterestLatencyQuality::default(),
        availability: ObservationAvailability::Authoritative,
        limitations,
    };
    let record = ObservationRecord::with_open_interest(
        Observation::new(
            ObservationHeader::new(
                DataClass::QualityMetadata,
                ObservationFamily::HistoricalOpenInterest,
                identity,
                limitations.iter(),
            ),
            ObservationPayload::OpenInterestSourceQuality(quality),
        ),
        Box::<[MetricSnapshot]>::default(),
        ignored_context(),
    );

    let replayed = crate::replay_open_interest_records(&[record])
        .expect("history quality replay")
        .expect("history-only snapshot");
    assert!(replayed.current.is_none());
    assert!(replayed.history.enabled);
    assert_eq!(
        replayed.history.availability,
        ObservationAvailability::Warming
    );
    assert_eq!(replayed.history.requests, 1);
}

#[test]
fn causal_replay_recomputes_current_metrics_and_ignores_historical_values() {
    let policy = v2_market_observation::OpenInterestPolicy {
        freshness_us: 5_000_000,
        max_join_skew_us: 100_000,
        metric_window_us: 1_000_000,
    };
    let mut reducer = v2_market_observation::OpenInterestReducer::new(policy).expect("reducer");
    let mut records = Vec::new();
    for (identity, value) in [(sample(1, 100), 1.0), (sample(2, 200), 3.0)] {
        let observation = current_observation_with_value(identity, value);
        let outcome = reducer.apply(observation, identity.receive_time_us);
        let snapshot = reducer.snapshot();
        records.push(ObservationRecord::with_open_interest(
            observation,
            [snapshot.relative_change, snapshot.marked_quote_amount],
            OpenInterestRecordContext {
                outcome,
                freshness_us: policy.freshness_us,
                max_join_skew_us: policy.max_join_skew_us,
                metric_window_us: policy.metric_window_us,
                relative_inputs: snapshot.relative_inputs,
                marked_inputs: snapshot.marked_inputs,
            },
        ));
    }

    let replayed = crate::replay_open_interest_records(&records)
        .expect("causal replay")
        .expect("current OI snapshot");

    assert_eq!(replayed.relative_change.value, Some(2.0));
    assert_eq!(replayed.current.expect("current").open_interest_base, 3.0);
    assert_eq!(replayed.history.received_rows, 0);
}

#[test]
fn source_quality_latency_round_trips_and_replays_without_becoming_market_value() {
    let identity = sample(9, 300);
    let limitations = v2_market_observation::LimitationSet::from_codes([
        LimitationCode::RateLimited,
        LimitationCode::AdmissionLoss,
    ]);
    let quality = OpenInterestSourceQuality {
        family: ObservationFamily::CurrentOpenInterest,
        identity,
        samples: 8,
        requests: 9,
        rate_limits: 1,
        failures: 0,
        queue_capacity: 16,
        queue_depth: 2,
        queue_high_water: 4,
        dropped_outputs: 1,
        backoff_us: 50_000,
        observed_cadence_us: Some(1_000_000),
        request_latency: OpenInterestLatencyQuality {
            current_us: Some(800),
            count: 9,
            p50_us: Some(500),
            p95_us: Some(700),
            p99_us: Some(800),
            max_us: Some(900),
            rejected_samples: 0,
        },
        availability: ObservationAvailability::Partial,
        limitations,
    };
    let record = ObservationRecord::with_open_interest(
        Observation::new(
            ObservationHeader::new(
                DataClass::QualityMetadata,
                ObservationFamily::CurrentOpenInterest,
                identity,
                limitations.iter(),
            ),
            ObservationPayload::OpenInterestSourceQuality(quality),
        ),
        Box::<[MetricSnapshot]>::default(),
        ignored_context(),
    );
    let bytes = crate::observation::encode_segment(std::slice::from_ref(&record)).expect("encode");

    assert_eq!(
        crate::observation::decode_segment(&bytes).expect("decode"),
        vec![record.clone()]
    );

    let policy = v2_market_observation::OpenInterestPolicy {
        freshness_us: 5_000_000,
        max_join_skew_us: 100_000,
        metric_window_us: 1_000_000,
    };
    let current = sample(1, 100);
    let mut reducer = v2_market_observation::OpenInterestReducer::new(policy).expect("reducer");
    let observation = current_observation_with_value(current, 2.0);
    let outcome = reducer.apply(observation, current.receive_time_us);
    let snapshot = reducer.snapshot();
    let current_record = ObservationRecord::with_open_interest(
        observation,
        [snapshot.relative_change, snapshot.marked_quote_amount],
        OpenInterestRecordContext {
            outcome,
            freshness_us: policy.freshness_us,
            max_join_skew_us: policy.max_join_skew_us,
            metric_window_us: policy.metric_window_us,
            relative_inputs: snapshot.relative_inputs,
            marked_inputs: snapshot.marked_inputs,
        },
    );
    let replayed = crate::replay_open_interest_records(&[current_record, record])
        .expect("replay")
        .expect("snapshot");

    assert_eq!(replayed.current_quality.samples, 8);
    assert_eq!(replayed.current_quality.drops, 1);
    assert_eq!(replayed.current.expect("current").open_interest_base, 2.0);
}

#[test]
fn causal_replay_reports_the_first_divergent_open_interest_metric() {
    let policy = v2_market_observation::OpenInterestPolicy {
        freshness_us: 5_000_000,
        max_join_skew_us: 100_000,
        metric_window_us: 1_000_000,
    };
    let mut reducer = v2_market_observation::OpenInterestReducer::new(policy).expect("reducer");
    let mut records = Vec::new();
    for (index, (identity, value)) in [(sample(1, 100), 10.0), (sample(2, 200), 20.0)]
        .into_iter()
        .enumerate()
    {
        let observation = current_observation_with_value(identity, value);
        let outcome = reducer.apply(observation, identity.receive_time_us);
        let snapshot = reducer.snapshot();
        let mut metrics = [snapshot.relative_change, snapshot.marked_quote_amount];
        if index == 1 {
            metrics[0].value = Some(9.0);
        }
        records.push(ObservationRecord::with_open_interest(
            observation,
            metrics,
            OpenInterestRecordContext {
                outcome,
                freshness_us: policy.freshness_us,
                max_join_skew_us: policy.max_join_skew_us,
                metric_window_us: policy.metric_window_us,
                relative_inputs: snapshot.relative_inputs,
                marked_inputs: snapshot.marked_inputs,
            },
        ));
    }

    let error = crate::replay_open_interest_records(&records).expect_err("metric must diverge");

    assert_eq!(
        error.first_divergent_input,
        "open-interest/generation-3/sequence-2"
    );
    assert_eq!(error.reason, "persisted metrics diverged");
}

#[test]
fn contradictory_open_interest_quality_is_rejected_before_persistence() {
    let identity = sample(9, 300);
    let limitations =
        v2_market_observation::LimitationSet::from_codes([LimitationCode::SourceUnavailable]);
    let quality = OpenInterestSourceQuality {
        family: ObservationFamily::CurrentOpenInterest,
        identity,
        samples: 8,
        requests: 8,
        rate_limits: 0,
        failures: 1,
        queue_capacity: 16,
        queue_depth: 0,
        queue_high_water: 1,
        dropped_outputs: 0,
        backoff_us: 0,
        observed_cadence_us: Some(1_000_000),
        request_latency: OpenInterestLatencyQuality {
            current_us: Some(10),
            count: 8,
            p50_us: Some(10),
            p95_us: Some(10),
            p99_us: Some(10),
            max_us: Some(10),
            rejected_samples: 0,
        },
        availability: ObservationAvailability::Authoritative,
        limitations,
    };
    let record = ObservationRecord::with_open_interest(
        Observation::new(
            ObservationHeader::new(
                DataClass::QualityMetadata,
                ObservationFamily::CurrentOpenInterest,
                identity,
                limitations.iter(),
            ),
            ObservationPayload::OpenInterestSourceQuality(quality),
        ),
        Box::<[MetricSnapshot]>::default(),
        ignored_context(),
    );

    assert!(crate::observation::encode_segment(&[record]).is_err());
}

#[test]
fn contradictory_historical_quality_is_rejected_before_persistence() {
    let identity = historical_sample(9, 300);
    let limitations =
        v2_market_observation::LimitationSet::from_codes([LimitationCode::DatasetOnly]);
    let quality = OpenInterestSourceQuality {
        family: ObservationFamily::HistoricalOpenInterest,
        identity,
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
        limitations,
    };
    let record = ObservationRecord::with_open_interest(
        Observation::new(
            ObservationHeader::new(
                DataClass::QualityMetadata,
                ObservationFamily::HistoricalOpenInterest,
                identity,
                limitations.iter(),
            ),
            ObservationPayload::OpenInterestSourceQuality(quality),
        ),
        Box::<[MetricSnapshot]>::default(),
        ignored_context(),
    );

    assert!(crate::observation::encode_segment(&[record]).is_err());
}

#[test]
fn corrupted_start_failure_quality_is_rejected_before_persistence() {
    let cases = [
        (
            ObservationFamily::CurrentOpenInterest,
            sample(1, 300),
            v2_market_observation::LimitationSet::from_codes([
                LimitationCode::SourceStartFailed,
                LimitationCode::SourceUnavailable,
            ]),
        ),
        (
            ObservationFamily::HistoricalOpenInterest,
            historical_sample(1, 300),
            v2_market_observation::LimitationSet::from_codes([
                LimitationCode::DatasetOnly,
                LimitationCode::SourceStartFailed,
            ]),
        ),
    ];
    for (family, identity, limitations) in cases {
        let quality = OpenInterestSourceQuality {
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
            backoff_us: 1,
            observed_cadence_us: None,
            request_latency: OpenInterestLatencyQuality::default(),
            availability: ObservationAvailability::Unavailable,
            limitations,
        };
        let record = ObservationRecord::with_open_interest(
            Observation::new(
                ObservationHeader::new(
                    DataClass::QualityMetadata,
                    family,
                    identity,
                    limitations.iter(),
                ),
                ObservationPayload::OpenInterestSourceQuality(quality),
            ),
            Box::<[MetricSnapshot]>::default(),
            ignored_context(),
        );

        assert!(crate::observation::encode_segment(&[record]).is_err());
    }
}

#[test]
fn impossible_ordinary_current_quality_is_rejected_before_persistence() {
    let identity = sample(1, 300);
    let quality = OpenInterestSourceQuality {
        family: ObservationFamily::CurrentOpenInterest,
        identity,
        samples: 1,
        requests: 1,
        rate_limits: 0,
        failures: 0,
        queue_capacity: 0,
        queue_depth: 0,
        queue_high_water: 0,
        dropped_outputs: 0,
        backoff_us: 0,
        observed_cadence_us: Some(0),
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
        limitations: v2_market_observation::LimitationSet::default(),
    };
    let record = ObservationRecord::with_open_interest(
        Observation::new(
            ObservationHeader::new(
                DataClass::QualityMetadata,
                ObservationFamily::CurrentOpenInterest,
                identity,
                [],
            ),
            ObservationPayload::OpenInterestSourceQuality(quality),
        ),
        Box::<[MetricSnapshot]>::default(),
        ignored_context(),
    );

    assert!(crate::observation::encode_segment(&[record]).is_err());
}

#[test]
fn impossible_unbounded_current_latency_window_is_rejected_before_persistence() {
    let identity = sample(513, 600);
    let quality = OpenInterestSourceQuality {
        family: ObservationFamily::CurrentOpenInterest,
        identity,
        samples: 513,
        requests: 513,
        rate_limits: 0,
        failures: 0,
        queue_capacity: 16,
        queue_depth: 0,
        queue_high_water: 1,
        dropped_outputs: 0,
        backoff_us: 0,
        observed_cadence_us: Some(1_000_000),
        request_latency: OpenInterestLatencyQuality {
            current_us: Some(10),
            count: 513,
            p50_us: Some(10),
            p95_us: Some(10),
            p99_us: Some(10),
            max_us: Some(10),
            rejected_samples: 0,
        },
        availability: ObservationAvailability::Authoritative,
        limitations: v2_market_observation::LimitationSet::default(),
    };
    let record = ObservationRecord::with_open_interest(
        Observation::new(
            ObservationHeader::new(
                DataClass::QualityMetadata,
                ObservationFamily::CurrentOpenInterest,
                identity,
                [],
            ),
            ObservationPayload::OpenInterestSourceQuality(quality),
        ),
        Box::<[MetricSnapshot]>::default(),
        ignored_context(),
    );

    assert!(crate::observation::encode_segment(&[record]).is_err());
}
