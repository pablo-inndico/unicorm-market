use v2_market_observation::{
    BasisContractType, DataClass, DivergencePolicy, IdentityProvenance, LimitationCode,
    LimitationSet, MarketFamily, Observation, ObservationFamily, ObservationHeader,
    ObservationPayload, PairIdentity, PerpetualTradePriceFact, ProviderBasisCandidate,
    ProviderBasisPeriod, ProviderBasisPolicy, ProviderBasisRecordKind, ProviderBasisSample,
    ProviderSampleIdentity, ReferenceAdmission, ReferenceFact, ReferenceObservationReducer,
    ReferenceSourceQuality, SampledSourceReason, SampledSourceState, SourceIdentity, SourceRoute,
    SpotTradePriceFact, TradeSide, VenueId,
};

use crate::{
    BaseCaptureRunId, ObservationAdmission, ObservationRecord, ObservationRecorderSet,
    ReferenceRecordContext, read_observation_family, replay_reference_records,
};

fn funding_observation() -> v2_market_observation::TypedObservation {
    let source = SourceIdentity::new(
        VenueId::Binance,
        MarketFamily::UsdM,
        PairIdentity::new("BTCUSDT").expect("pair"),
        SourceRoute::FundingPolicy,
        IdentityProvenance::PayloadVerified,
        1,
        11,
        13,
    );
    let sample = ProviderSampleIdentity::new(source, 1, 100, 110).expect("sample");
    Observation::new(
        ObservationHeader::new(
            DataClass::ProviderAggregateSample,
            ObservationFamily::FundingPolicy,
            sample,
            [],
        ),
        ObservationPayload::FundingPolicy {
            adjusted_rate_cap: 0.0075,
            adjusted_rate_floor: -0.0075,
            funding_interval_hours: 8,
        },
    )
}

fn ordinary_observation() -> v2_market_observation::TypedObservation {
    let source = SourceIdentity::new(
        VenueId::Binance,
        MarketFamily::UsdM,
        PairIdentity::new("BTCUSDT").expect("pair"),
        SourceRoute::FuturesPublicTrade,
        IdentityProvenance::PayloadVerified,
        1,
        11,
        13,
    );
    let sample = ProviderSampleIdentity::new(source, 1, 100, 110).expect("sample");
    Observation::new(
        ObservationHeader::new(
            DataClass::DirectMarketEvent,
            ObservationFamily::ExecutedTrade,
            sample,
            [],
        ),
        ObservationPayload::ExecutedTrade {
            side: TradeSide::Buy,
            price: 100.0,
            total_quantity: 1.0,
        },
    )
}

#[test]
fn reference_context_round_trips_after_an_explicit_zero_metric_prefix() {
    let context = ReferenceRecordContext::new(
        ReferenceAdmission::new(111, 1).expect("admission"),
        300_000_000,
        20,
    );
    let record = ObservationRecord::with_reference(funding_observation(), context);

    let bytes = crate::observation::encode_segment(std::slice::from_ref(&record)).expect("encode");
    assert!(bytes.windows(5).any(|window| window == b"M1\0R1"));
    let decoded = crate::observation::decode_segment(&bytes).expect("decode");

    assert_eq!(decoded, vec![record]);
}

#[test]
fn ordinary_rows_still_omit_the_reference_trailer() {
    let record = ObservationRecord::from(ordinary_observation());
    let bytes = crate::observation::encode_segment(&[record]).expect("encode");
    assert!(!bytes.windows(2).any(|window| window == b"R1"));
}

#[test]
fn source_quality_round_trips_and_replays_without_fabricating_a_market_fact() {
    let pair = PairIdentity::new("BTCUSDT").expect("pair");
    let identity = ProviderSampleIdentity::new(
        SourceIdentity::new(
            VenueId::Binance,
            MarketFamily::UsdM,
            pair,
            SourceRoute::FundingPolicy,
            IdentityProvenance::PayloadVerified,
            1,
            11,
            13,
        ),
        2,
        210,
        210,
    )
    .expect("quality identity");
    let reason = SampledSourceReason::RateLimited;
    let quality = ReferenceSourceQuality {
        family: ObservationFamily::FundingPolicy,
        identity,
        state: SampledSourceState::RateLimited,
        reason,
        requests: 2,
        provider_weight: 0,
        rate_limits: 1,
        queue_depth: 0,
        queue_high_water: 1,
        dropped_outputs: 0,
        backoff_us: 1_000_000,
        limitations: reason.limitations(),
    };
    let admission = ReferenceAdmission::new(211, 1).expect("admission");
    let mut live = ReferenceObservationReducer::new(
        11,
        13,
        pair,
        DivergencePolicy::new(300_000_000, 20).expect("divergence policy"),
        ProviderBasisPolicy::new(300_000_000, 20).expect("provider policy"),
    );
    live.accept_source_quality(quality, admission)
        .expect("quality accepted");
    let expected = live.snapshot(admission.admission_time_us);
    let observation = Observation::new(
        ObservationHeader::new(
            DataClass::QualityMetadata,
            ObservationFamily::FundingPolicy,
            identity,
            quality.limitations.iter(),
        ),
        ObservationPayload::ReferenceSourceQuality(quality),
    );
    let record = ObservationRecord::with_reference(
        observation,
        ReferenceRecordContext::from_snapshot(admission, 300_000_000, 20, &expected),
    );

    let bytes = crate::observation::encode_segment(std::slice::from_ref(&record)).expect("encode");
    let decoded = crate::observation::decode_segment(&bytes).expect("decode");
    let replayed = replay_reference_records(&decoded)
        .expect("quality replay")
        .expect("reference snapshot");

    assert_eq!(decoded, vec![record]);
    assert_eq!(replayed, expected);
    assert!(replayed.funding_policy.is_none());
    assert_eq!(
        replayed.funding_policy_quality.expect("quality state").fact,
        quality
    );

    let mut wrong_route = bytes.clone();
    let route_offset = 8 + 4 + 4 + 2 + 2 + 2 + 2;
    wrong_route[route_offset..route_offset + 2]
        .copy_from_slice(&SourceRoute::ProviderBasis.code().to_le_bytes());
    assert!(
        crate::observation::decode_segment(&wrong_route).is_err(),
        "checksum-valid quality cannot cross FundingPolicy with ProviderBasis route"
    );

    let payload_offset = bytes
        .windows(4)
        .position(|window| window == [9, 1, SampledSourceState::RateLimited.code(), reason.code()])
        .expect("quality payload marker");
    let mut wrong_state = bytes;
    wrong_state[payload_offset + 2] = SampledSourceState::Unavailable.code();
    assert!(
        crate::observation::decode_segment(&wrong_state).is_err(),
        "Unavailable cannot carry the dedicated RateLimited reason"
    );
}

#[test]
fn bounded_recorder_preserves_the_owner_computed_reference_context() {
    let mut candidate = v2_runtime_core::SettingsCandidate::minimal("BTCUSDT");
    candidate.observation_policy.executed_trade_bridge = true;
    candidate.observation_policy.companion_recording_enabled = true;
    let settings = v2_runtime_core::SettingsPort::new()
        .apply(candidate)
        .expect("settings");
    let mut observation = ordinary_observation();
    observation.header.sample.source.settings_revision = settings.revision();
    observation.header.sample.source.settings_fingerprint = settings.fingerprint();
    let context = ReferenceRecordContext::new(
        ReferenceAdmission::new(111, 1).expect("admission"),
        settings.candidate().stale_after_us,
        settings.candidate().max_cross_source_skew_us,
    );
    let base_id = BaseCaptureRunId::new("reference-context-base").expect("base id");
    let root = std::env::temp_dir().join(format!(
        "v2-reference-context-{}-{}",
        std::process::id(),
        settings.fingerprint()
    ));
    let _ = std::fs::remove_dir_all(&root);
    let recorder =
        ObservationRecorderSet::start(root.clone(), settings.clone(), base_id.clone(), 1, 2)
            .expect("recorder");

    assert_eq!(
        recorder.try_record_with_context_lazy(observation, settings.clone(), Some(context), || {
            Box::new([])
        },),
        ObservationAdmission::Accepted
    );
    recorder.close().expect("close");
    let capture = read_observation_family(
        &root,
        &base_id,
        settings.revision(),
        settings.fingerprint(),
        ObservationFamily::ExecutedTrade,
    )
    .expect("capture");

    assert_eq!(capture.records.len(), 1);
    assert_eq!(capture.records[0].reference.as_deref(), Some(&context));
    std::fs::remove_dir_all(root).expect("cleanup");
}

#[test]
fn complete_reference_context_round_trips_every_derived_input_identity() {
    let end = 900_000_000;
    let spot_source = SourceIdentity::new(
        VenueId::Binance,
        MarketFamily::Spot,
        PairIdentity::new("BTCUSDT").expect("pair"),
        SourceRoute::SpotPublicTrade,
        IdentityProvenance::PayloadVerified,
        1,
        11,
        13,
    );
    let perpetual_source = SourceIdentity::new(
        VenueId::Binance,
        MarketFamily::UsdM,
        PairIdentity::new("BTCUSDT").expect("pair"),
        SourceRoute::FuturesPublicTrade,
        IdentityProvenance::PayloadVerified,
        1,
        11,
        13,
    );
    let mut trade_limitations = LimitationSet::default();
    trade_limitations.insert(LimitationCode::ProviderAggregatedExecution);
    let spot = SpotTradePriceFact {
        identity: ProviderSampleIdentity::new(spot_source, 1, end - 10, end - 8).expect("spot"),
        side: TradeSide::Buy,
        price: 60_000.0,
        quantity: 1.0,
        limitations: trade_limitations,
    };
    let perpetual = PerpetualTradePriceFact {
        identity: ProviderSampleIdentity::new(perpetual_source, 2, end - 9, end - 7)
            .expect("perpetual"),
        side: TradeSide::Buy,
        price: 60_030.0,
        quantity: 1.0,
        limitations: trade_limitations,
    };
    let mut reducer = ReferenceObservationReducer::new(
        11,
        13,
        PairIdentity::new("BTCUSDT").expect("pair"),
        DivergencePolicy::new(300_000_000, 20).expect("divergence policy"),
        ProviderBasisPolicy::new(300_000_000, 20).expect("provider policy"),
    );
    reducer
        .accept_fact(
            ReferenceFact::SpotTrade(spot),
            ReferenceAdmission::new(end - 6, 1).expect("spot admission"),
        )
        .expect("spot accepted");
    let admission = ReferenceAdmission::new(end - 5, 2).expect("perpetual admission");
    reducer
        .accept_fact(ReferenceFact::PerpetualTrade(perpetual), admission)
        .expect("perpetual accepted");
    reducer.on_timer(end).expect("timer");
    let context =
        ReferenceRecordContext::from_snapshot(admission, 300_000_000, 20, &reducer.snapshot(end));
    let observation = Observation::new(
        ObservationHeader::new(
            DataClass::DirectMarketEvent,
            ObservationFamily::ExecutedTrade,
            perpetual.identity,
            [],
        ),
        ObservationPayload::ExecutedTrade {
            side: perpetual.side,
            price: perpetual.price,
            total_quantity: perpetual.quantity,
        },
    );
    let record = ObservationRecord::with_reference(observation, context);

    let bytes = crate::observation::encode_segment(std::slice::from_ref(&record)).expect("encode");
    let decoded = crate::observation::decode_segment(&bytes).expect("decode");

    assert_eq!(decoded, vec![record]);
}

#[test]
fn unknown_or_truncated_reference_trailers_fail_closed() {
    let context = ReferenceRecordContext::new(
        ReferenceAdmission::new(111, 1).expect("admission"),
        300_000_000,
        20,
    );
    let record = ObservationRecord::with_reference(funding_observation(), context);
    let bytes = crate::observation::encode_segment(&[record]).expect("encode");
    let trailer = bytes
        .windows(2)
        .position(|window| window == b"R1")
        .expect("R1 trailer");
    let mut unknown = bytes.clone();
    unknown[trailer + 6..trailer + 8].copy_from_slice(&2_u16.to_le_bytes());
    assert!(crate::observation::decode_segment(&unknown).is_err());

    let mut truncated = bytes;
    truncated.pop();
    assert!(crate::observation::decode_segment(&truncated).is_err());
}

#[test]
fn provisional_then_exact_boundary_confirmation_replays_the_live_snapshot() {
    let start = 600_000_000;
    let end = 900_000_000;
    let skew = 20;
    let pair = PairIdentity::new("BTCUSDT").expect("pair");
    let mut live = ReferenceObservationReducer::new(
        11,
        13,
        pair,
        DivergencePolicy::new(300_000_000, skew).expect("divergence policy"),
        ProviderBasisPolicy::new(300_000_000, skew).expect("provider policy"),
    );
    let mut aggregate_limitation = LimitationSet::default();
    aggregate_limitation.insert(LimitationCode::ProviderAggregatedExecution);
    let spot = SpotTradePriceFact {
        identity: ProviderSampleIdentity::new(
            SourceIdentity::new(
                VenueId::Binance,
                MarketFamily::Spot,
                pair,
                SourceRoute::SpotPublicTrade,
                IdentityProvenance::PayloadVerified,
                1,
                11,
                13,
            ),
            1,
            end - 10,
            end - 8,
        )
        .expect("spot"),
        side: TradeSide::Buy,
        price: 60_000.0,
        quantity: 1.0,
        limitations: aggregate_limitation,
    };
    let perpetual = PerpetualTradePriceFact {
        identity: ProviderSampleIdentity::new(
            SourceIdentity::new(
                VenueId::Binance,
                MarketFamily::UsdM,
                pair,
                SourceRoute::FuturesPublicTrade,
                IdentityProvenance::PayloadVerified,
                1,
                11,
                13,
            ),
            2,
            end - 9,
            end - 7,
        )
        .expect("perpetual"),
        side: TradeSide::Buy,
        price: 60_030.0,
        quantity: 1.0,
        limitations: aggregate_limitation,
    };
    let mut records = Vec::new();
    for (fact, admission) in [
        (
            ReferenceFact::SpotTrade(spot),
            ReferenceAdmission::new(end - 6, 1).expect("spot admission"),
        ),
        (
            ReferenceFact::PerpetualTrade(perpetual),
            ReferenceAdmission::new(end - 5, 2).expect("perpetual admission"),
        ),
    ] {
        live.accept_fact(fact, admission).expect("trade accepted");
        let (identity, side, price, quantity) = match fact {
            ReferenceFact::SpotTrade(value) => {
                (value.identity, value.side, value.price, value.quantity)
            }
            ReferenceFact::PerpetualTrade(value) => {
                (value.identity, value.side, value.price, value.quantity)
            }
            _ => unreachable!(),
        };
        let observation = Observation::new(
            ObservationHeader::new(
                DataClass::DirectMarketEvent,
                ObservationFamily::ExecutedTrade,
                identity,
                [],
            ),
            ObservationPayload::ExecutedTrade {
                side,
                price,
                total_quantity: quantity,
            },
        );
        records.push(ObservationRecord::with_reference(
            observation,
            ReferenceRecordContext::from_snapshot(
                admission,
                300_000_000,
                skew,
                &live.snapshot(admission.admission_time_us),
            ),
        ));
    }
    let provider_source = SourceIdentity::new(
        VenueId::Binance,
        MarketFamily::UsdM,
        pair,
        SourceRoute::ProviderBasis,
        IdentityProvenance::PayloadVerified,
        1,
        11,
        13,
    );
    for (sequence, receive_time_us, ordinal) in [(3, end + skew - 1, 3), (4, end + skew, 4)] {
        let candidate = ProviderBasisCandidate {
            identity: ProviderSampleIdentity::new(
                provider_source,
                sequence,
                start,
                receive_time_us,
            )
            .expect("provider identity"),
            contract_type: BasisContractType::Perpetual,
            period: ProviderBasisPeriod::FiveMinutes,
            period_start_us: start,
            index_price: 60_000.0,
            futures_price: 60_030.0,
            absolute_basis: 30.0,
            basis_rate: 0.0005,
            annualized_basis_rate: Some(0.05256),
        };
        let admission = ReferenceAdmission::new(receive_time_us + 1, ordinal).expect("admission");
        let sample = live
            .accept_provider_candidate(candidate, admission)
            .expect("provider accepted");
        records.push(provider_record(
            sample,
            ReferenceRecordContext::from_snapshot(
                admission,
                300_000_000,
                skew,
                &live.snapshot(admission.admission_time_us),
            ),
        ));
    }
    let bytes = crate::observation::encode_segment(&records).expect("encode");
    let decoded = crate::observation::decode_segment(&bytes).expect("decode");
    let replayed = replay_reference_records(&decoded)
        .expect("replay")
        .expect("reference snapshot");
    let mut reverse_storage_order = decoded.clone();
    reverse_storage_order.reverse();
    let reordered = replay_reference_records(&reverse_storage_order)
        .expect("owner admission order overrides storage order")
        .expect("reference snapshot");
    let expected = live.snapshot(end + skew + 1);

    assert_eq!(replayed, expected);
    assert_eq!(reordered, expected);
    assert_eq!(
        replayed
            .periods
            .latest
            .expect("provider period")
            .provider_period_revision,
        Some(1)
    );
    assert!(
        replayed
            .periods
            .latest
            .expect("provider period")
            .closed_at_confirmation
    );
}

#[test]
fn persisted_boundary_watermark_replays_a_timer_before_a_non_periodic_fact() {
    let end = 900_000_000;
    let pair = PairIdentity::new("BTCUSDT").expect("pair");
    let mut live = ReferenceObservationReducer::new(
        11,
        13,
        pair,
        DivergencePolicy::new(300_000_000, 20).expect("divergence policy"),
        ProviderBasisPolicy::new(300_000_000, 20).expect("provider policy"),
    );
    let trade_fact = |family, route, sequence, event_time_us, receive_time_us| {
        let identity = ProviderSampleIdentity::new(
            SourceIdentity::new(
                VenueId::Binance,
                family,
                pair,
                route,
                IdentityProvenance::PayloadVerified,
                1,
                11,
                13,
            ),
            sequence,
            event_time_us,
            receive_time_us,
        )
        .expect("trade identity");
        (
            identity,
            ReferenceAdmission::new(receive_time_us + 1, sequence).expect("admission"),
        )
    };
    let (spot_identity, spot_admission) = trade_fact(
        MarketFamily::Spot,
        SourceRoute::SpotPublicTrade,
        1,
        end - 10,
        end - 8,
    );
    let (perpetual_identity, perpetual_admission) = trade_fact(
        MarketFamily::UsdM,
        SourceRoute::FuturesPublicTrade,
        2,
        end - 9,
        end - 7,
    );
    let mut trade_limitations = LimitationSet::default();
    trade_limitations.insert(LimitationCode::ProviderAggregatedExecution);
    let spot = SpotTradePriceFact {
        identity: spot_identity,
        side: TradeSide::Buy,
        price: 60_000.0,
        quantity: 1.0,
        limitations: trade_limitations,
    };
    let perpetual = PerpetualTradePriceFact {
        identity: perpetual_identity,
        side: TradeSide::Buy,
        price: 60_030.0,
        quantity: 1.0,
        limitations: trade_limitations,
    };
    let mut records = Vec::new();
    for (fact, admission) in [
        (ReferenceFact::SpotTrade(spot), spot_admission),
        (
            ReferenceFact::PerpetualTrade(perpetual),
            perpetual_admission,
        ),
    ] {
        live.accept_fact(fact, admission).expect("trade accepted");
        let (identity, price) = match fact {
            ReferenceFact::SpotTrade(value) => (value.identity, value.price),
            ReferenceFact::PerpetualTrade(value) => (value.identity, value.price),
            _ => unreachable!(),
        };
        records.push(ObservationRecord::with_reference(
            Observation::new(
                ObservationHeader::new(
                    DataClass::DirectMarketEvent,
                    ObservationFamily::ExecutedTrade,
                    identity,
                    [],
                ),
                ObservationPayload::ExecutedTrade {
                    side: TradeSide::Buy,
                    price,
                    total_quantity: 1.0,
                },
            ),
            ReferenceRecordContext::from_snapshot(
                admission,
                300_000_000,
                20,
                &live.snapshot(admission.admission_time_us),
            ),
        ));
    }
    let timer_admission = ReferenceAdmission::new(end, 3).expect("timer admission");
    assert!(
        live.accept_timer(end, timer_admission)
            .expect("timer closes boundary")
    );
    records.push(ObservationRecord::with_reference(
        Observation::new(
            ObservationHeader::new(
                DataClass::V2DerivedMetric,
                ObservationFamily::ProviderBasis,
                perpetual_identity,
                [],
            ),
            ObservationPayload::ReferenceCheckpoint { timer_us: end },
        ),
        ReferenceRecordContext::from_snapshot(
            timer_admission,
            300_000_000,
            20,
            &live.snapshot(timer_admission.admission_time_us),
        ),
    ));

    let bytes = crate::observation::encode_segment(&records).expect("checkpoint codec");
    let decoded = crate::observation::decode_segment(&bytes).expect("checkpoint decode");
    let replayed = replay_reference_records(&decoded)
        .expect("persisted timer watermark replays")
        .expect("snapshot");
    assert_eq!(replayed, live.snapshot(timer_admission.admission_time_us));
    assert_eq!(replayed.periods.retained_checkpoints, 1);
}

#[test]
fn outside_retention_audit_survives_codec_recorder_and_causal_replay() {
    let mut candidate = v2_runtime_core::SettingsCandidate::minimal("BTCUSDT");
    candidate.observation_policy.provider_basis_sampler_enabled = true;
    let settings = v2_runtime_core::SettingsPort::new()
        .apply(candidate)
        .expect("settings");
    let pair = PairIdentity::new("BTCUSDT").expect("pair");
    let stale_after_us = 600_000_000;
    let skew = 20;
    let mut live = ReferenceObservationReducer::new(
        settings.revision(),
        settings.fingerprint(),
        pair,
        DivergencePolicy::new(stale_after_us, skew).expect("divergence policy"),
        ProviderBasisPolicy::new(stale_after_us, skew).expect("provider policy"),
    );
    let source = SourceIdentity::new(
        VenueId::Binance,
        MarketFamily::UsdM,
        pair,
        SourceRoute::ProviderBasis,
        IdentityProvenance::PayloadVerified,
        1,
        settings.revision(),
        settings.fingerprint(),
    );
    let base_id = BaseCaptureRunId::new("outside-retention-base").expect("base id");
    let root = std::env::temp_dir().join(format!(
        "v2-outside-retention-{}-{}",
        std::process::id(),
        settings.fingerprint()
    ));
    let _ = std::fs::remove_dir_all(&root);
    let recorder =
        ObservationRecorderSet::start(root.clone(), settings.clone(), base_id.clone(), 1, 5)
            .expect("recorder");

    for (sequence, period_start_us) in
        [(1, 300_000_000), (2, 600_000_000), (3, 900_000_000), (4, 0)]
    {
        let receive_time_us = if sequence == 4 {
            1_200_000_001
        } else {
            period_start_us + 300_000_001
        };
        let admission = ReferenceAdmission::new(receive_time_us + 1, sequence).expect("admission");
        let sample = live
            .accept_provider_candidate(
                ProviderBasisCandidate {
                    identity: ProviderSampleIdentity::new(
                        source,
                        sequence,
                        period_start_us,
                        receive_time_us,
                    )
                    .expect("identity"),
                    contract_type: BasisContractType::Perpetual,
                    period: ProviderBasisPeriod::FiveMinutes,
                    period_start_us,
                    index_price: 60_000.0,
                    futures_price: 60_030.0,
                    absolute_basis: 30.0,
                    basis_rate: 0.0005,
                    annualized_basis_rate: Some(0.05256),
                },
                admission,
            )
            .expect("provider accepted");
        let context = ReferenceRecordContext::from_snapshot(
            admission,
            stale_after_us,
            skew,
            &live.snapshot(admission.admission_time_us),
        );
        let record = provider_record(sample, context);
        assert_eq!(
            recorder.try_record_with_context_lazy(
                record.observation,
                settings.clone(),
                Some(context),
                || Box::new([]),
            ),
            ObservationAdmission::Accepted
        );
    }
    recorder.close().expect("close");
    let capture = read_observation_family(
        &root,
        &base_id,
        settings.revision(),
        settings.fingerprint(),
        ObservationFamily::ProviderBasis,
    )
    .expect("capture");
    let outside = capture
        .records
        .iter()
        .find(|record| {
            matches!(
                record.observation.payload,
                ObservationPayload::ProviderBasis {
                    record_kind: ProviderBasisRecordKind::OutsideRetentionAudit,
                    provider_period_revision: None,
                    is_new_value: false,
                    ..
                }
            )
        })
        .expect("outside audit row");
    assert!(
        outside
            .observation
            .header
            .limitations
            .contains(LimitationCode::ProviderPeriodOutsideRetention)
    );
    let replayed = replay_reference_records(&capture.records)
        .expect("causal replay")
        .expect("snapshot");
    assert_eq!(replayed, live.snapshot(1_200_000_002));
    assert_eq!(replayed.periods.retained_periods, 3);
    assert_ne!(
        replayed
            .periods
            .latest
            .expect("latest retained")
            .period_start_us,
        0
    );
    std::fs::remove_dir_all(root).expect("cleanup");
}

fn provider_record(
    sample: ProviderBasisSample,
    context: ReferenceRecordContext,
) -> ObservationRecord {
    ObservationRecord::with_reference(
        Observation::new(
            ObservationHeader::new(
                DataClass::ProviderAggregateSample,
                ObservationFamily::ProviderBasis,
                sample.identity,
                sample.limitations.iter(),
            ),
            ObservationPayload::ProviderBasis {
                contract_type: sample.contract_type,
                period: sample.period,
                period_start_us: sample.period_start_us,
                index_price: sample.index_price,
                futures_price: sample.futures_price,
                absolute_basis: sample.absolute_basis,
                basis_rate: sample.basis_rate,
                annualized_basis_rate: sample.annualized_basis_rate,
                provider_period_revision: sample.provider_period_revision,
                record_kind: sample.record_kind,
                is_new_value: sample.is_new_value,
                closed_at_confirmation: sample.closed_at_confirmation,
            },
        ),
        context,
    )
}
