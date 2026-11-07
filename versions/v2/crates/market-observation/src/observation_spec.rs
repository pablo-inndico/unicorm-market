use super::*;

#[test]
fn closed_codes_round_trip_and_unknown_codes_fail_closed() {
    for value in DataClass::ALL {
        assert_eq!(DataClass::from_code(value.code()), Ok(value));
    }
    for value in ObservationFamily::ALL {
        assert_eq!(ObservationFamily::from_code(value.code()), Ok(value));
    }
    for value in IdentityProvenance::ALL {
        assert_eq!(IdentityProvenance::from_code(value.code()), Ok(value));
    }
    for value in LimitationCode::ALL {
        assert_eq!(LimitationCode::from_code(value.code()), Ok(value));
    }
    for value in MetricId::ALL {
        assert_eq!(MetricId::from_code(value.code()), Ok(value));
    }
    for value in FormulaId::ALL {
        assert_eq!(FormulaId::from_code(value.code()), Ok(value));
    }

    assert_eq!(DataClass::from_code(99), Err(IdentityError::UnknownCode));
    assert_eq!(
        ObservationFamily::from_code(99),
        Err(IdentityError::UnknownCode)
    );
    assert_eq!(
        CanonicalUnit::from_code("percent"),
        Err(MeasurementError::UnknownUnit)
    );
}

#[test]
fn typed_identity_preserves_route_payload_and_settings_provenance() {
    let pair = PairIdentity::new("BTCUSDT").expect("valid pair");
    let source = SourceIdentity::new(
        VenueId::Binance,
        MarketFamily::UsdM,
        pair,
        SourceRoute::FuturesPublicTrade,
        IdentityProvenance::PayloadVerified,
        3,
        7,
        11,
    );
    let sample =
        ProviderSampleIdentity::new(source, 42, 1_000_000, 1_000_010).expect("causal sample");

    assert_eq!(sample.source, source);
    assert_eq!(sample.provider_sequence, 42);
    assert_eq!(sample.receive_lag_us(), 10);
    assert_eq!(sample.source.settings_revision, 7);
    assert_eq!(sample.source.source_generation, 3);
    assert_eq!(sample.source.settings_fingerprint, 11);
    assert!(PairIdentity::new("btc/usdt").is_err());
    assert!(ProviderSampleIdentity::new(sample.source, 43, 20, 19).is_err());
}

#[test]
fn metric_identity_declares_formula_unit_and_window() {
    let identity = MetricIdentity::new(
        MetricId::SpotPerpetualBasis,
        FormulaId::SpotPerpetualBasisV1,
        CanonicalUnit::BasisPoints,
        600_000_000,
    )
    .expect("valid bounded metric identity");

    assert_eq!(identity.unit, CanonicalUnit::BasisPoints);
    assert_eq!(identity.window_us, 600_000_000);
    assert!(
        MetricIdentity::new(
            MetricId::SpotPerpetualBasis,
            FormulaId::SpotPerpetualBasisV1,
            CanonicalUnit::BasisPoints,
            0,
        )
        .is_err()
    );
}

#[test]
fn immutable_observation_keeps_class_source_limitations_and_payload() {
    let source = SourceIdentity::new(
        VenueId::Binance,
        MarketFamily::UsdM,
        PairIdentity::new("BTCUSDT").expect("valid pair"),
        SourceRoute::FuturesPublicTrade,
        IdentityProvenance::RouteConfigured,
        1,
        3,
        5,
    );
    let header = ObservationHeader::new(
        DataClass::DirectMarketEvent,
        ObservationFamily::ExecutedTrade,
        ProviderSampleIdentity::new(source, 9, 10, 12).expect("causal sample"),
        [LimitationCode::PayloadIdentityMissing],
    );
    let observation = Observation::new(header, 17_u64);

    assert_eq!(observation.payload, 17);
    assert_eq!(observation.header.limitations.len(), 1);
    assert_eq!(
        observation.header.schema_version,
        OBSERVATION_SCHEMA_VERSION
    );
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct TestItem(u64);

impl Sequenced for TestItem {
    fn sequence(&self) -> u64 {
        self.0
    }
}

#[test]
fn sequence_window_is_bounded_ordered_and_rejects_rewrites() {
    let mut window = BoundedSequenceWindow::new(2).expect("non-zero capacity");
    assert_eq!(window.push(TestItem(1)), Ok(None));
    assert_eq!(window.push(TestItem(2)), Ok(None));
    assert_eq!(window.push(TestItem(3)), Ok(Some(TestItem(1))));
    assert_eq!(window.push(TestItem(3)), Err(TestItem(3)));
    assert_eq!(
        window.values().iter().cloned().collect::<Vec<_>>(),
        vec![TestItem(2), TestItem(3)]
    );
    assert_eq!(window.capacity(), 2);
}

fn rpi_trade(
    sequence: u64,
    receive_time_us: u64,
    total: f64,
    non_rpi: Option<f64>,
) -> RpiExecutedTrade {
    RpiExecutedTrade {
        sequence,
        receive_time_us,
        total_quantity: total,
        non_rpi_quantity: non_rpi,
    }
}

#[test]
fn rpi_executed_reducer_computes_checked_quantity_and_share() {
    let mut reducer = RpiExecutedReducer::new(100, 8).unwrap();
    assert_eq!(
        reducer.apply(rpi_trade(1, 100, 2.0, Some(1.5))),
        RpiReducerOutcome::Applied
    );
    assert_eq!(
        reducer.apply(rpi_trade(2, 150, 3.0, Some(2.0))),
        RpiReducerOutcome::Applied
    );

    let snapshot = reducer.snapshot();
    assert_eq!(snapshot.total_quantity, 5.0);
    assert_eq!(snapshot.non_rpi_covered_samples, 2);
    assert_eq!(snapshot.quantity.value, Some(1.5));
    assert_eq!(snapshot.share.value, Some(0.3));
    assert_eq!(
        snapshot.quantity.identity.metric,
        MetricId::RpiExecutedQuantity
    );
    assert_eq!(
        snapshot.quantity.identity.formula,
        FormulaId::RpiExecutedQuantityV2
    );
    assert_eq!(snapshot.quantity.identity.unit, CanonicalUnit::BaseQuantity);
    assert_eq!(snapshot.share.identity.metric, MetricId::RpiExecutedShare);
    assert_eq!(
        snapshot.share.identity.formula,
        FormulaId::RpiExecutedShareV2
    );
    assert_eq!(snapshot.share.identity.unit, CanonicalUnit::Fraction);
    assert_eq!(snapshot.share.identity.window_us, 100);
}

#[test]
fn missing_non_rpi_quantity_is_partial_until_the_sample_leaves_the_exact_window() {
    let mut reducer = RpiExecutedReducer::new(100, 8).unwrap();
    assert_eq!(
        reducer.apply(rpi_trade(1, 100, 2.0, None)),
        RpiReducerOutcome::Applied
    );
    let partial = reducer.snapshot();
    assert_eq!(partial.quantity.value, None);
    assert_eq!(partial.share.value, None);
    assert_eq!(
        partial.quantity.availability,
        ObservationAvailability::Partial
    );
    assert!(
        partial
            .quantity
            .limitations
            .contains(LimitationCode::MissingNonRpiQuantity)
    );

    assert_eq!(
        reducer.apply(rpi_trade(2, 201, 4.0, Some(3.0))),
        RpiReducerOutcome::Applied
    );
    let recovered = reducer.snapshot();
    assert_eq!(recovered.quantity.value, Some(1.0));
    assert_eq!(recovered.share.value, Some(0.25));
    assert_eq!(
        recovered.quantity.availability,
        ObservationAvailability::Authoritative
    );
}

#[test]
fn reducer_rejects_corrupt_or_non_deterministic_trade_order_without_rewriting_state() {
    let mut reducer = RpiExecutedReducer::new(100, 8).unwrap();
    assert_eq!(
        reducer.apply(rpi_trade(1, 100, 1.0, Some(0.5))),
        RpiReducerOutcome::Applied
    );
    let before = reducer.snapshot();
    assert_eq!(
        reducer.apply(rpi_trade(2, 101, 1.0, Some(2.0))),
        RpiReducerOutcome::RejectedInvalid
    );
    assert_eq!(
        reducer.apply(rpi_trade(1, 102, 1.0, Some(0.5))),
        RpiReducerOutcome::RejectedOrder
    );
    assert_eq!(
        reducer.apply(rpi_trade(3, 99, 1.0, Some(0.5))),
        RpiReducerOutcome::RejectedOrder
    );
    assert_eq!(reducer.snapshot(), before);
}

#[test]
fn zero_total_has_exact_zero_quantity_but_no_fabricated_share() {
    let mut reducer = RpiExecutedReducer::new(100, 8).unwrap();
    assert_eq!(
        reducer.apply(rpi_trade(1, 100, 0.0, Some(0.0))),
        RpiReducerOutcome::Applied
    );
    let snapshot = reducer.snapshot();
    assert_eq!(snapshot.quantity.value, Some(0.0));
    assert_eq!(
        snapshot.quantity.availability,
        ObservationAvailability::Authoritative
    );
    assert_eq!(snapshot.share.value, None);
    assert_eq!(
        snapshot.share.availability,
        ObservationAvailability::Partial
    );
    assert!(
        snapshot
            .share
            .limitations
            .contains(LimitationCode::ZeroDenominator)
    );
}

#[test]
fn arithmetic_overflow_and_capacity_eviction_revoke_exactness_only_for_the_window() {
    let mut overflow = RpiExecutedReducer::new(100, 8).unwrap();
    assert_eq!(
        overflow.apply(rpi_trade(1, 100, f64::MAX, Some(0.0))),
        RpiReducerOutcome::Applied
    );
    assert_eq!(
        overflow.apply(rpi_trade(2, 101, f64::MAX, Some(0.0))),
        RpiReducerOutcome::AppliedOverflow
    );
    let overflowed = overflow.snapshot();
    assert_eq!(overflowed.quantity.value, None);
    assert!(
        overflowed
            .quantity
            .limitations
            .contains(LimitationCode::ArithmeticOverflow)
    );
    assert_eq!(
        overflow.apply(rpi_trade(3, 202, 2.0, Some(1.0))),
        RpiReducerOutcome::Applied
    );
    assert_eq!(overflow.snapshot().share.value, Some(0.5));

    let mut bounded = RpiExecutedReducer::new(100, 1).unwrap();
    assert_eq!(
        bounded.apply(rpi_trade(1, 100, 2.0, Some(1.0))),
        RpiReducerOutcome::Applied
    );
    assert_eq!(
        bounded.apply(rpi_trade(2, 150, 4.0, Some(3.0))),
        RpiReducerOutcome::Applied
    );
    let pressured = bounded.snapshot();
    assert_eq!(pressured.quantity.value, None);
    assert!(
        pressured
            .quantity
            .limitations
            .contains(LimitationCode::ReducerCapacityLoss)
    );
    assert_eq!(
        bounded.apply(rpi_trade(3, 251, 4.0, Some(3.0))),
        RpiReducerOutcome::Applied
    );
    assert_eq!(bounded.snapshot().share.value, Some(0.25));
}
