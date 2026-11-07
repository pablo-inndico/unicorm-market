use super::*;

fn source(market_family: MarketFamily, route: SourceRoute) -> SourceIdentity {
    SourceIdentity::new(
        VenueId::Binance,
        market_family,
        PairIdentity::new("BTCUSDT").expect("valid pair"),
        route,
        IdentityProvenance::PayloadVerified,
        7,
        11,
        13,
    )
}

fn sample(
    market_family: MarketFamily,
    route: SourceRoute,
    sequence: u64,
    event_time_us: u64,
    receive_time_us: u64,
) -> ProviderSampleIdentity {
    ProviderSampleIdentity::new(
        source(market_family, route),
        sequence,
        event_time_us,
        receive_time_us,
    )
    .expect("causal provider sample")
}

#[test]
fn spot_and_perpetual_executions_are_distinct_aggregated_trade_facts() {
    let limitation = LimitationSet::from_codes([LimitationCode::ProviderAggregatedExecution]);
    let spot = SpotTradePriceFact {
        identity: sample(
            MarketFamily::Spot,
            SourceRoute::SpotPublicTrade,
            41,
            100,
            101,
        ),
        side: TradeSide::Buy,
        price: 60_000.0,
        quantity: 0.25,
        limitations: limitation,
    };
    let perpetual = PerpetualTradePriceFact {
        identity: sample(
            MarketFamily::UsdM,
            SourceRoute::FuturesPublicTrade,
            42,
            100,
            102,
        ),
        side: TradeSide::Sell,
        price: 60_012.0,
        quantity: 0.5,
        limitations: limitation,
    };

    assert_eq!(spot.data_class(), DataClass::DirectMarketEvent);
    assert_eq!(perpetual.data_class(), DataClass::DirectMarketEvent);
    assert_eq!(spot.identity.source.market_family, MarketFamily::Spot);
    assert_eq!(perpetual.identity.source.market_family, MarketFamily::UsdM);
    assert!(
        spot.limitations
            .contains(LimitationCode::ProviderAggregatedExecution)
    );
    assert!(
        perpetual
            .limitations
            .contains(LimitationCode::ProviderAggregatedExecution)
    );
}

#[test]
fn mark_index_settlement_and_funding_keep_separate_provider_semantics() {
    let identity = sample(MarketFamily::UsdM, SourceRoute::MarkPrice, 77, 200, 205);
    let mark = MarkPriceFact {
        identity,
        price: 60_020.0,
    };
    let index = IndexPriceFact {
        identity,
        price: 60_000.0,
    };
    let settlement = EstimatedSettlementPriceFact {
        identity,
        price: 59_995.0,
    };
    let funding = CurrentFundingFact {
        identity,
        funding_rate: Some(0.0001),
        next_funding_time_us: Some(28_800_000_000),
    };

    assert_eq!(mark.data_class(), DataClass::ProviderAggregateSample);
    assert_eq!(index.data_class(), DataClass::ProviderAggregateSample);
    assert_eq!(settlement.data_class(), DataClass::ProviderAggregateSample);
    assert_eq!(funding.data_class(), DataClass::ProviderAggregateSample);
    assert_eq!(mark.identity, index.identity);
    assert_eq!(index.identity, funding.identity);
    assert_ne!(mark.price, index.price);
    assert_ne!(settlement.price, index.price);
    assert_eq!(funding.next_funding_time_us, Some(28_800_000_000));
}

#[test]
fn funding_policy_is_an_adjustment_sample_not_a_funding_rate() {
    let policy = FundingPolicyAdjustmentSample {
        identity: sample(MarketFamily::UsdM, SourceRoute::FundingPolicy, 9, 300, 310),
        adjusted_rate_cap: 0.0075,
        adjusted_rate_floor: -0.0075,
        funding_interval_hours: 4,
    };
    let current = CurrentFundingFact {
        identity: sample(MarketFamily::UsdM, SourceRoute::MarkPrice, 10, 300, 301),
        funding_rate: Some(0.0002),
        next_funding_time_us: Some(14_400_000_000),
    };

    assert_eq!(policy.data_class(), DataClass::ProviderAggregateSample);
    assert_eq!(policy.identity.source.route, SourceRoute::FundingPolicy);
    assert_eq!(current.identity.source.route, SourceRoute::MarkPrice);
    assert_eq!(policy.funding_interval_hours, 4);
    assert!(policy.adjusted_rate_cap > current.funding_rate.unwrap());
    assert!(policy.adjusted_rate_floor < 0.0);
}

#[test]
fn provider_basis_keeps_period_contract_price_and_rate_outside_trade_truth() {
    let basis = ProviderBasisSample {
        identity: sample(
            MarketFamily::UsdM,
            SourceRoute::ProviderBasis,
            12,
            600_000_000,
            900_000_020,
        ),
        contract_type: BasisContractType::Perpetual,
        period: ProviderBasisPeriod::FiveMinutes,
        period_start_us: 600_000_000,
        index_price: 60_000.0,
        futures_price: 60_030.0,
        absolute_basis: 30.0,
        basis_rate: 0.0005,
        annualized_basis_rate: Some(0.05256),
        admission: ReferenceAdmission::new(900_000_021, 1).expect("admission"),
        provider_period_revision: Some(1),
        record_kind: ProviderBasisRecordKind::ValueRevision,
        is_new_value: true,
        closed_at_confirmation: true,
        limitations: LimitationSet::default(),
    };
    let executed = PerpetualTradePriceFact {
        identity: sample(
            MarketFamily::UsdM,
            SourceRoute::FuturesPublicTrade,
            13,
            899_000_000,
            899_000_010,
        ),
        side: TradeSide::Buy,
        price: 60_028.0,
        quantity: 0.1,
        limitations: LimitationSet::from_codes([LimitationCode::ProviderAggregatedExecution]),
    };

    assert_eq!(basis.data_class(), DataClass::ProviderAggregateSample);
    assert_eq!(executed.data_class(), DataClass::DirectMarketEvent);
    assert_eq!(basis.identity.event_time_us, basis.period_start_us);
    assert_ne!(basis.futures_price, executed.price);
    assert_eq!(basis.period.duration_us(), 300_000_000);
    assert_eq!(basis.provider_period_revision, Some(1));
    assert!(basis.is_new_value);
}

#[test]
fn equal_basis_confirmation_preserves_value_revision_and_later_receive_time() {
    let confirmation = ProviderBasisSample {
        identity: sample(
            MarketFamily::UsdM,
            SourceRoute::ProviderBasis,
            13,
            600_000_000,
            900_000_020,
        ),
        contract_type: BasisContractType::Perpetual,
        period: ProviderBasisPeriod::FiveMinutes,
        period_start_us: 600_000_000,
        index_price: 60_000.0,
        futures_price: 60_030.0,
        absolute_basis: 30.0,
        basis_rate: 0.0005,
        annualized_basis_rate: Some(0.05256),
        admission: ReferenceAdmission::new(900_000_021, 1).expect("admission"),
        provider_period_revision: Some(1),
        record_kind: ProviderBasisRecordKind::SameValueConfirmation,
        is_new_value: false,
        closed_at_confirmation: true,
        limitations: LimitationSet::default(),
    };

    assert_eq!(confirmation.provider_period_revision, Some(1));
    assert!(!confirmation.is_new_value);
    assert_eq!(confirmation.record_kind.code(), 2);
    assert!(confirmation.closed_at_confirmation);
    assert!(confirmation.identity.receive_time_us > confirmation.period_start_us);
}

#[test]
fn slice_c_identity_codes_are_append_only_and_unknown_record_kinds_fail_closed() {
    assert_eq!(ObservationFamily::FundingPolicy.code(), 11);
    assert_eq!(ObservationFamily::ProviderBasis.code(), 12);
    assert_eq!(LimitationCode::ProviderAggregatedExecution.code(), 16);
    assert_eq!(LimitationCode::ProviderNotReported.code(), 17);
    assert_eq!(LimitationCode::ProvisionalProviderPeriod.code(), 18);
    assert_eq!(LimitationCode::ProviderPeriodOutsideRetention.code(), 19);
    assert_eq!(LimitationCode::NotComparablePeriod.code(), 20);
    assert_eq!(MetricId::ProviderBasisReconciliation.code(), 10);
    assert_eq!(FormulaId::ProviderBasisReconciliationV1.code(), 8);
    assert_ne!(
        MetricId::ProviderBasisReconciliation,
        MetricId::SpotPerpetualBasis
    );
    assert_eq!(ProviderBasisRecordKind::ValueRevision.code(), 1);
    assert_eq!(ProviderBasisRecordKind::SameValueConfirmation.code(), 2);
    assert_eq!(ProviderBasisRecordKind::OutsideRetentionAudit.code(), 3);
    assert_eq!(
        ProviderBasisRecordKind::from_code(4),
        Err(IdentityError::UnknownCode)
    );
}

fn spot_fact(price: f64, event_time_us: u64, receive_time_us: u64) -> SpotTradePriceFact {
    SpotTradePriceFact {
        identity: sample(
            MarketFamily::Spot,
            SourceRoute::SpotPublicTrade,
            event_time_us,
            event_time_us,
            receive_time_us,
        ),
        side: TradeSide::Buy,
        price,
        quantity: 1.0,
        limitations: LimitationSet::from_codes([LimitationCode::ProviderAggregatedExecution]),
    }
}

fn perpetual_fact(price: f64, event_time_us: u64, receive_time_us: u64) -> PerpetualTradePriceFact {
    PerpetualTradePriceFact {
        identity: sample(
            MarketFamily::UsdM,
            SourceRoute::FuturesPublicTrade,
            event_time_us,
            event_time_us,
            receive_time_us,
        ),
        side: TradeSide::Sell,
        price,
        quantity: 1.0,
        limitations: LimitationSet::from_codes([LimitationCode::ProviderAggregatedExecution]),
    }
}

fn reference_prices(mark: f64, index: f64, event_time_us: u64) -> (MarkPriceFact, IndexPriceFact) {
    let identity = sample(
        MarketFamily::UsdM,
        SourceRoute::MarkPrice,
        event_time_us,
        event_time_us,
        event_time_us + 1,
    );
    (
        MarkPriceFact {
            identity,
            price: mark,
        },
        IndexPriceFact {
            identity,
            price: index,
        },
    )
}

fn divergence_policy() -> DivergencePolicy {
    DivergencePolicy::new(1_000, 100).expect("positive bounded policy")
}

#[test]
fn divergence_reducers_preserve_exact_bps_sign_and_input_identities() {
    let spot = spot_fact(100.0, 1_000, 1_001);
    let perpetual = perpetual_fact(101.0, 1_010, 1_011);
    let basis = SpotPerpetualBasisReducer::new(divergence_policy()).assess(
        Some(&spot),
        Some(&perpetual),
        1_020,
    );

    assert_eq!(basis.metric.identity.metric, MetricId::SpotPerpetualBasis);
    assert_eq!(
        basis.metric.identity.formula,
        FormulaId::SpotPerpetualBasisV1
    );
    assert_eq!(basis.metric.identity.unit, CanonicalUnit::BasisPoints);
    assert_eq!(basis.data_class(), DataClass::V2DerivedMetric);
    assert!((basis.metric.value.expect("basis") - 100.0).abs() < 1e-9);
    assert_eq!(
        basis.metric.availability,
        ObservationAvailability::Authoritative
    );
    assert_eq!(basis.reference_input, Some(spot.identity));
    assert_eq!(basis.comparison_input, Some(perpetual.identity));

    let (mark, index) = reference_prices(99.0, 100.0, 2_000);
    let premium =
        MarkIndexPremiumReducer::new(divergence_policy()).assess(Some(&mark), Some(&index), 2_010);

    assert_eq!(premium.metric.identity.metric, MetricId::MarkIndexPremium);
    assert_eq!(
        premium.metric.identity.formula,
        FormulaId::MarkIndexPremiumV1
    );
    assert_eq!(premium.metric.identity.unit, CanonicalUnit::BasisPoints);
    assert_eq!(premium.data_class(), DataClass::V2DerivedMetric);
    assert!((premium.metric.value.expect("premium") + 100.0).abs() < 1e-9);
    assert_eq!(
        premium.metric.availability,
        ObservationAvailability::Authoritative
    );
    assert_eq!(premium.reference_input, Some(index.identity));
    assert_eq!(premium.comparison_input, Some(mark.identity));
}

#[test]
fn divergence_reducers_require_strictly_positive_denominators() {
    let zero_spot = spot_fact(0.0, 1_000, 1_001);
    let perpetual = perpetual_fact(100.0, 1_000, 1_001);
    let basis = SpotPerpetualBasisReducer::new(divergence_policy()).assess(
        Some(&zero_spot),
        Some(&perpetual),
        1_010,
    );
    assert_eq!(basis.metric.value, None);
    assert_eq!(
        basis.metric.availability,
        ObservationAvailability::Unavailable
    );
    assert!(
        basis
            .metric
            .limitations
            .contains(LimitationCode::ZeroDenominator)
    );

    let (mark, zero_index) = reference_prices(100.0, 0.0, 2_000);
    let premium = MarkIndexPremiumReducer::new(divergence_policy()).assess(
        Some(&mark),
        Some(&zero_index),
        2_010,
    );
    assert_eq!(premium.metric.value, None);
    assert!(
        premium
            .metric
            .limitations
            .contains(LimitationCode::ZeroDenominator)
    );

    let zero_perpetual = perpetual_fact(0.0, 2_500, 2_501);
    let valid_spot = spot_fact(100.0, 2_500, 2_501);
    let zero_basis = SpotPerpetualBasisReducer::new(divergence_policy()).assess(
        Some(&valid_spot),
        Some(&zero_perpetual),
        2_510,
    );
    assert_eq!(zero_basis.metric.value, None);
    assert!(
        zero_basis
            .metric
            .limitations
            .contains(LimitationCode::InvalidProviderValue)
    );

    let (zero_mark, valid_index) = reference_prices(0.0, 100.0, 2_600);
    let zero_premium = MarkIndexPremiumReducer::new(divergence_policy()).assess(
        Some(&zero_mark),
        Some(&valid_index),
        2_610,
    );
    assert_eq!(zero_premium.metric.value, None);
    assert!(
        zero_premium
            .metric
            .limitations
            .contains(LimitationCode::InvalidProviderValue)
    );

    for invalid_price in [-1.0, f64::NAN, f64::INFINITY] {
        let invalid_spot = spot_fact(invalid_price, 3_000, 3_001);
        let invalid_perpetual = perpetual_fact(invalid_price, 3_000, 3_001);
        let valid_spot = spot_fact(100.0, 3_000, 3_001);
        let valid_perpetual = perpetual_fact(100.0, 3_000, 3_001);
        for basis in [
            SpotPerpetualBasisReducer::new(divergence_policy()).assess(
                Some(&invalid_spot),
                Some(&valid_perpetual),
                3_010,
            ),
            SpotPerpetualBasisReducer::new(divergence_policy()).assess(
                Some(&valid_spot),
                Some(&invalid_perpetual),
                3_010,
            ),
        ] {
            assert_eq!(basis.metric.value, None);
            assert!(
                basis
                    .metric
                    .limitations
                    .contains(LimitationCode::InvalidProviderValue)
            );
        }

        let (invalid_mark, valid_index) = reference_prices(invalid_price, 100.0, 4_000);
        let (valid_mark, invalid_index) = reference_prices(100.0, invalid_price, 4_000);
        for premium in [
            MarkIndexPremiumReducer::new(divergence_policy()).assess(
                Some(&invalid_mark),
                Some(&valid_index),
                4_010,
            ),
            MarkIndexPremiumReducer::new(divergence_policy()).assess(
                Some(&valid_mark),
                Some(&invalid_index),
                4_010,
            ),
        ] {
            assert_eq!(premium.metric.value, None);
            assert!(
                premium
                    .metric
                    .limitations
                    .contains(LimitationCode::InvalidProviderValue)
            );
        }
    }
}

#[test]
fn stale_divergence_inputs_do_not_publish_a_value() {
    let spot = spot_fact(100.0, 1_000, 1_001);
    let perpetual = perpetual_fact(101.0, 1_010, 1_011);
    let basis = SpotPerpetualBasisReducer::new(divergence_policy()).assess(
        Some(&spot),
        Some(&perpetual),
        2_011,
    );

    assert_eq!(basis.metric.value, None);
    assert_eq!(basis.metric.availability, ObservationAvailability::Stale);
    assert!(
        basis
            .metric
            .limitations
            .contains(LimitationCode::StaleInput)
    );

    let (mark, index) = reference_prices(101.0, 100.0, 3_000);
    let premium =
        MarkIndexPremiumReducer::new(divergence_policy()).assess(Some(&mark), Some(&index), 4_001);
    assert_eq!(premium.metric.value, None);
    assert_eq!(premium.metric.availability, ObservationAvailability::Stale);
    assert!(
        premium
            .metric
            .limitations
            .contains(LimitationCode::StaleInput)
    );
}

#[test]
fn excessive_event_time_skew_invalidates_spot_perpetual_basis() {
    let spot = spot_fact(100.0, 1_000, 1_001);
    let perpetual = perpetual_fact(101.0, 1_101, 1_102);
    let basis = SpotPerpetualBasisReducer::new(divergence_policy()).assess(
        Some(&spot),
        Some(&perpetual),
        1_110,
    );

    assert_eq!(basis.metric.value, None);
    assert_eq!(
        basis.metric.availability,
        ObservationAvailability::Unavailable
    );
    assert!(
        basis
            .metric
            .limitations
            .contains(LimitationCode::ExcessiveJoinSkew)
    );
}

#[test]
fn future_causal_inputs_beyond_clock_tolerance_fail_closed() {
    let spot = spot_fact(100.0, 2_000, 2_001);
    let perpetual = perpetual_fact(101.0, 2_010, 2_011);
    let basis = SpotPerpetualBasisReducer::new(divergence_policy()).assess(
        Some(&spot),
        Some(&perpetual),
        1_899,
    );

    assert_eq!(basis.metric.value, None);
    assert_eq!(
        basis.metric.availability,
        ObservationAvailability::Unavailable
    );
    assert!(
        basis
            .metric
            .limitations
            .contains(LimitationCode::InvalidProviderValue)
    );

    let (mark, index) = reference_prices(101.0, 100.0, 3_000);
    let premium =
        MarkIndexPremiumReducer::new(divergence_policy()).assess(Some(&mark), Some(&index), 2_899);
    assert_eq!(premium.metric.value, None);
    assert_eq!(
        premium.metric.availability,
        ObservationAvailability::Unavailable
    );
    assert!(
        premium
            .metric
            .limitations
            .contains(LimitationCode::InvalidProviderValue)
    );

    let mut event_future_spot = spot_fact(100.0, 1_800, 1_801);
    event_future_spot.identity.event_time_us = 2_001;
    let causal_perpetual = perpetual_fact(101.0, 1_800, 1_801);
    let event_future_basis = SpotPerpetualBasisReducer::new(divergence_policy()).assess(
        Some(&event_future_spot),
        Some(&causal_perpetual),
        1_900,
    );
    assert_eq!(event_future_basis.metric.value, None);

    let receive_future_spot = spot_fact(100.0, 1_800, 2_001);
    let receive_future_basis = SpotPerpetualBasisReducer::new(divergence_policy()).assess(
        Some(&receive_future_spot),
        Some(&causal_perpetual),
        1_900,
    );
    assert_eq!(receive_future_basis.metric.value, None);

    let (mut event_future_mark, mut event_future_index) = reference_prices(101.0, 100.0, 1_800);
    event_future_mark.identity.event_time_us = 2_001;
    event_future_index.identity.event_time_us = 2_001;
    let event_future_premium = MarkIndexPremiumReducer::new(divergence_policy()).assess(
        Some(&event_future_mark),
        Some(&event_future_index),
        1_900,
    );
    assert_eq!(event_future_premium.metric.value, None);

    let (mut receive_future_mark, mut receive_future_index) = reference_prices(101.0, 100.0, 1_800);
    receive_future_mark.identity.receive_time_us = 2_001;
    receive_future_index.identity.receive_time_us = 2_001;
    let receive_future_premium = MarkIndexPremiumReducer::new(divergence_policy()).assess(
        Some(&receive_future_mark),
        Some(&receive_future_index),
        1_900,
    );
    for assessment in [
        event_future_basis,
        receive_future_basis,
        event_future_premium,
        receive_future_premium,
    ] {
        assert_eq!(
            assessment.metric.availability,
            ObservationAvailability::Unavailable
        );
        assert!(
            assessment
                .metric
                .limitations
                .contains(LimitationCode::InvalidProviderValue)
        );
    }
}

#[test]
fn route_or_envelope_mismatch_cannot_be_calculated() {
    let mut spot = spot_fact(100.0, 1_000, 1_001);
    spot.identity.source.route = SourceRoute::FuturesPublicTrade;
    let perpetual = perpetual_fact(101.0, 1_000, 1_001);
    let basis = SpotPerpetualBasisReducer::new(divergence_policy()).assess(
        Some(&spot),
        Some(&perpetual),
        1_010,
    );
    assert_eq!(basis.metric.value, None);
    assert!(
        basis
            .metric
            .limitations
            .contains(LimitationCode::UnsupportedRoute)
    );

    let (mark, mut index) = reference_prices(101.0, 100.0, 2_000);
    index.identity.provider_sequence += 1;
    let premium =
        MarkIndexPremiumReducer::new(divergence_policy()).assess(Some(&mark), Some(&index), 2_010);
    assert_eq!(premium.metric.value, None);
    assert!(
        premium
            .metric
            .limitations
            .contains(LimitationCode::InvalidProviderValue)
    );

    let (_, original_index) = reference_prices(101.0, 100.0, 2_000);
    let mut pair_mismatch = original_index;
    pair_mismatch.identity.source.pair = PairIdentity::new("ETHUSDT").expect("valid pair");
    let mut revision_mismatch = original_index;
    revision_mismatch.identity.source.settings_revision += 1;
    let mut fingerprint_mismatch = original_index;
    fingerprint_mismatch.identity.source.settings_fingerprint += 1;
    let mut generation_mismatch = original_index;
    generation_mismatch.identity.source.source_generation += 1;
    let mut event_time_mismatch = original_index;
    event_time_mismatch.identity.event_time_us += 1;
    let mut receive_time_mismatch = original_index;
    receive_time_mismatch.identity.receive_time_us += 1;
    let mut provenance_mismatch = original_index;
    provenance_mismatch.identity.source.provenance = IdentityProvenance::RouteConfigured;
    for mismatched_index in [
        pair_mismatch,
        revision_mismatch,
        fingerprint_mismatch,
        generation_mismatch,
        event_time_mismatch,
        receive_time_mismatch,
        provenance_mismatch,
    ] {
        let assessment = MarkIndexPremiumReducer::new(divergence_policy()).assess(
            Some(&mark),
            Some(&mismatched_index),
            2_010,
        );
        assert_eq!(assessment.metric.value, None);
        assert_eq!(
            assessment.metric.availability,
            ObservationAvailability::Unavailable
        );
        assert!(
            assessment
                .metric
                .limitations
                .contains(LimitationCode::InvalidProviderValue)
        );
    }

    let (mut wrong_route_mark, mut wrong_route_index) = reference_prices(101.0, 100.0, 3_000);
    wrong_route_mark.identity.source.route = SourceRoute::ProviderBasis;
    wrong_route_index.identity.source.route = SourceRoute::ProviderBasis;
    let wrong_route = MarkIndexPremiumReducer::new(divergence_policy()).assess(
        Some(&wrong_route_mark),
        Some(&wrong_route_index),
        3_010,
    );
    assert_eq!(wrong_route.metric.value, None);
    assert!(
        wrong_route
            .metric
            .limitations
            .contains(LimitationCode::UnsupportedRoute)
    );

    let (mut wrong_family_mark, mut wrong_family_index) = reference_prices(101.0, 100.0, 4_000);
    wrong_family_mark.identity.source.market_family = MarketFamily::CoinM;
    wrong_family_index.identity.source.market_family = MarketFamily::CoinM;
    let wrong_family = MarkIndexPremiumReducer::new(divergence_policy()).assess(
        Some(&wrong_family_mark),
        Some(&wrong_family_index),
        4_010,
    );
    assert_eq!(wrong_family.metric.value, None);
    assert!(
        wrong_family
            .metric
            .limitations
            .contains(LimitationCode::UnsupportedRoute)
    );
}

#[test]
fn spot_perpetual_basis_requires_family_pair_and_settings_compatibility() {
    let spot = spot_fact(100.0, 1_000, 1_001);
    let perpetual = perpetual_fact(101.0, 1_000, 1_001);

    let mut wrong_pair = perpetual;
    wrong_pair.identity.source.pair = PairIdentity::new("ETHUSDT").expect("valid pair");
    let mut wrong_family = perpetual;
    wrong_family.identity.source.market_family = MarketFamily::CoinM;
    let mut wrong_revision = perpetual;
    wrong_revision.identity.source.settings_revision += 1;
    let mut wrong_fingerprint = perpetual;
    wrong_fingerprint.identity.source.settings_fingerprint += 1;

    for incompatible in [wrong_pair, wrong_revision, wrong_fingerprint] {
        let basis = SpotPerpetualBasisReducer::new(divergence_policy()).assess(
            Some(&spot),
            Some(&incompatible),
            1_010,
        );
        assert_eq!(basis.metric.value, None);
        assert_eq!(
            basis.metric.availability,
            ObservationAvailability::Unavailable
        );
        assert!(
            basis
                .metric
                .limitations
                .contains(LimitationCode::InvalidProviderValue)
        );
    }

    let wrong_family_assessment = SpotPerpetualBasisReducer::new(divergence_policy()).assess(
        Some(&spot),
        Some(&wrong_family),
        1_010,
    );
    assert_eq!(wrong_family_assessment.metric.value, None);
    assert!(
        wrong_family_assessment
            .metric
            .limitations
            .contains(LimitationCode::UnsupportedRoute)
    );
}

#[test]
fn absent_divergence_inputs_are_explicitly_unavailable_not_zero() {
    let spot = spot_fact(100.0, 900, 901);
    let perpetual = perpetual_fact(101.0, 900, 901);
    let (mark, index) = reference_prices(101.0, 100.0, 900);
    let basis_reducer = SpotPerpetualBasisReducer::new(divergence_policy());
    let premium_reducer = MarkIndexPremiumReducer::new(divergence_policy());

    let assessments = [
        basis_reducer.assess(None, None, 1_000),
        basis_reducer.assess(None, Some(&perpetual), 1_000),
        basis_reducer.assess(Some(&spot), None, 1_000),
        premium_reducer.assess(None, None, 1_000),
        premium_reducer.assess(None, Some(&index), 1_000),
        premium_reducer.assess(Some(&mark), None, 1_000),
    ];
    for assessment in assessments {
        assert_eq!(assessment.metric.value, None);
        assert_eq!(
            assessment.metric.availability,
            ObservationAvailability::Unavailable
        );
        assert!(
            assessment
                .metric
                .limitations
                .contains(LimitationCode::PayloadIdentityMissing)
        );
    }
    assert_eq!(assessments[0].reference_input, None);
    assert_eq!(assessments[0].comparison_input, None);
    assert_eq!(assessments[1].comparison_input, Some(perpetual.identity));
    assert_eq!(assessments[2].reference_input, Some(spot.identity));
    assert_eq!(assessments[4].reference_input, Some(index.identity));
    assert_eq!(assessments[5].comparison_input, Some(mark.identity));
}
