use std::sync::Arc;

use crate::{
    AggressorSide, AggressorTradeEvent, BookDepth, BookLevel, BookValidity, ContextAggregator,
    CrossMarketCalculator, DerivativesPressureCalculator, EvidenceAuthority,
    ExecutedFlowCalculator, InstrumentGrid, LiquidityDynamicsCalculator, MarkPriceEvent,
    MarketEvent, MarketEvidenceStage, MarketStateSnapshot, MeasurementUnit, OpenInterestSample,
    ReferencePriceEvent, SettingsCandidate, SettingsPort, SourceIdentity, SourceVenue,
};

fn identity(venue: SourceVenue, sequence: u64, event_time_us: u64) -> SourceIdentity {
    SourceIdentity {
        venue,
        instrument: "BTCUSDT".to_owned(),
        sequence,
        event_time_us,
        receive_time_us: event_time_us + 100,
        source_revision: 7,
        source_fingerprint: 11,
    }
}

fn trade(side: AggressorSide, sequence: u64, event_time_us: u64) -> AggressorTradeEvent {
    AggressorTradeEvent {
        source: identity(SourceVenue::FuturesPerpetual, sequence, event_time_us),
        side,
        price: 100.0,
        quantity: 2.0,
    }
}

#[test]
fn executed_flow_preserves_sign_units_and_fixed_memory() {
    let mut flow = ExecutedFlowCalculator::new(1_000_000, 2);
    flow.observe(&trade(AggressorSide::Buy, 1, 1_000_000));
    flow.observe(&trade(AggressorSide::Sell, 2, 1_100_000));
    flow.observe(&trade(AggressorSide::Buy, 3, 1_200_000));

    let snapshot = flow.snapshot(1_200_100, 500_000);
    assert_eq!(flow.retained_events(), 2);
    assert_eq!(snapshot.authority, EvidenceAuthority::Warming);
    assert_eq!(snapshot.quality.temporal_coverage_bps, 1_000);
    assert_eq!(
        snapshot.metric("signed_quote_notional").unwrap().unit,
        MeasurementUnit::QuoteAmount
    );
    assert_eq!(
        snapshot.metric("signed_quote_notional").unwrap().value,
        Some(0.0)
    );
}

#[test]
fn executed_flow_rejects_out_of_order_and_duplicate_events() {
    let mut flow = ExecutedFlowCalculator::new(1_000_000, 8);
    flow.observe(&trade(AggressorSide::Buy, 2, 2_000));
    flow.observe(&trade(AggressorSide::Sell, 1, 1_000));
    flow.observe(&trade(AggressorSide::Sell, 2, 2_000));

    let snapshot = flow.snapshot(2_100, 5_000);
    assert_eq!(flow.retained_events(), 1);
    assert_eq!(
        snapshot.metric("signed_quote_notional").unwrap().value,
        Some(200.0)
    );
}

#[test]
fn executed_flow_capacity_pressure_is_measured_instead_of_claiming_full_coverage() {
    let mut flow = ExecutedFlowCalculator::new(1_000, 2);
    flow.observe(&trade(AggressorSide::Buy, 1, 1_000));
    flow.observe(&trade(AggressorSide::Sell, 2, 1_500));
    flow.observe(&trade(AggressorSide::Buy, 3, 1_900));

    let snapshot = flow.snapshot(2_000, 5_000);
    assert_eq!(snapshot.quality.sample_coverage_bps, 6_666);
    assert!(snapshot.quality.source_limited);
    assert!(snapshot.limitation.contains("exceeded bounded retention"));
    assert!(
        snapshot
            .limitation
            .contains("warm-up or requested-window coverage is incomplete")
    );
    assert_ne!(snapshot.authority, EvidenceAuthority::Authoritative);
}

#[test]
fn evidence_replay_is_deterministic_for_identical_point_in_time_inputs() {
    let settings = SettingsPort::new();
    let shared = settings
        .apply(SettingsCandidate::minimal("BTCUSDT"))
        .unwrap();
    let context = ContextAggregator::from_settings(Some(Arc::clone(&shared))).snapshot();
    let market = book(1, 2.0, 3.0);
    let events = [
        MarketEvent::AggressorTrade(trade(AggressorSide::Buy, 1, 1_000)),
        MarketEvent::AggressorTrade(trade(AggressorSide::Sell, 2, 2_000)),
    ];
    let replay = || {
        let mut stage = MarketEvidenceStage::from_settings(Some(Arc::clone(&shared)));
        for event in &events {
            stage.apply(event, &market, &context);
        }
        stage.snapshot().clone()
    };

    assert_eq!(replay(), replay());
}

#[test]
fn loss_lineage_revokes_authority_for_the_affected_evidence_window() {
    let settings = SettingsPort::new();
    let shared = settings
        .apply(SettingsCandidate::minimal("BTCUSDT"))
        .unwrap();
    let context = ContextAggregator::from_settings(Some(Arc::clone(&shared))).snapshot();
    let market = book(1, 2.0, 3.0);
    let mut stage = MarketEvidenceStage::from_settings(Some(shared));
    stage.apply(
        &MarketEvent::AggressorTrade(trade(AggressorSide::Buy, 1, 1)),
        &market,
        &context,
    );
    stage.apply(
        &MarketEvent::AggressorTrade(trade(AggressorSide::Sell, 2, 120_000_001)),
        &market,
        &context,
    );
    assert_eq!(
        stage.snapshot().executed_flow.authority,
        EvidenceAuthority::Authoritative
    );

    stage.observe_loss(120_000_100, 3);
    stage.apply(
        &MarketEvent::AggressorTrade(trade(AggressorSide::Buy, 3, 120_000_101)),
        &market,
        &context,
    );
    assert_eq!(
        stage.snapshot().executed_flow.authority,
        EvidenceAuthority::Unavailable
    );
    assert_eq!(stage.snapshot().executed_flow.quality.loss_count, 3);
    assert!(!stage.snapshot().executed_flow.quality.sequence_continuous);
}

#[test]
fn cross_market_rejects_future_leakage_and_excessive_join_skew() {
    let mut cross = CrossMarketCalculator::new(500);
    cross.observe_futures(100.0, identity(SourceVenue::FuturesPerpetual, 1, 10_000));
    cross.observe_spot(99.0, identity(SourceVenue::Spot, 1, 11_000));

    let snapshot = cross.snapshot(11_100, 5_000);
    assert_eq!(snapshot.authority, EvidenceAuthority::Unavailable);
    assert!(
        snapshot
            .limitation
            .contains("cross-source skew exceeds policy")
    );
    assert!(snapshot.limitation.contains("join skew"));
    assert_eq!(snapshot.metric("divergence_bps").unwrap().value, None);
}

#[test]
fn evidence_stage_receives_the_exact_shared_settings_snapshot() {
    let settings = SettingsPort::new();
    let shared = settings
        .apply(SettingsCandidate::minimal("BTCUSDT"))
        .unwrap();
    let stage = MarketEvidenceStage::from_settings(Some(Arc::clone(&shared)));

    assert!(Arc::ptr_eq(
        stage.settings_snapshot().expect("settings"),
        &shared
    ));
}

#[test]
fn changing_visible_rows_preserves_evidence_state_and_uses_canonical_depth() {
    let settings = SettingsPort::new();
    let shared = settings
        .apply(SettingsCandidate::minimal("BTCUSDT"))
        .unwrap();
    let context = ContextAggregator::from_settings(Some(Arc::clone(&shared))).snapshot();
    let mut stage = MarketEvidenceStage::from_settings(Some(shared));
    let grid = InstrumentGrid::decimal_atoms();
    let first = book_with_levels(1, 20);
    let second = book_with_levels(2, 20);
    stage.apply(
        &MarketEvent::DepthSnapshot(crate::DepthSnapshot {
            symbol: "BTCUSDT".to_owned(),
            last_update_id: 1,
            source_generation: 1,
            grid,
            bids: vec![],
            asks: vec![],
            exchange_time_us: 1_000,
            received_time_us: 1_100,
        }),
        &first,
        &context,
    );
    stage.apply(
        &MarketEvent::Depth(crate::DepthDelta {
            symbol: "BTCUSDT".to_owned(),
            first_update_id: 2,
            final_update_id: 2,
            previous_final_update_id: Some(1),
            source_generation: 1,
            grid,
            bids: vec![],
            asks: vec![],
            exchange_time_us: 2_000,
            received_time_us: 2_100,
        }),
        &second,
        &context,
    );
    assert_eq!(stage.snapshot().liquidity.quality.rank_coverage_bps, 200);
    let evidence_revision = stage.snapshot().revision;

    let mut view_only = SettingsCandidate::minimal("BTCUSDT");
    view_only.book_depth = BookDepth::L1000;
    let applied = settings.apply(view_only).unwrap();
    stage.apply_settings_snapshot(Arc::clone(&applied));

    assert_eq!(stage.snapshot().revision, evidence_revision);
    assert!(Arc::ptr_eq(stage.settings_snapshot().unwrap(), &applied));
}

#[test]
fn stale_source_is_unavailable_instead_of_neutral() {
    let mut flow = ExecutedFlowCalculator::new(1_000_000, 8);
    flow.observe(&trade(AggressorSide::Buy, 1, 1_000));

    let snapshot = flow.snapshot(10_000, 2_000);
    assert_eq!(snapshot.authority, EvidenceAuthority::Stale);
    assert!(
        snapshot
            .limitation
            .contains("source freshness budget exceeded")
    );
    assert!(snapshot.metrics.iter().all(|metric| metric.value.is_none()));
}

#[test]
fn liquidity_changes_preserve_unknown_cause() {
    let mut calculator = LiquidityDynamicsCalculator::new(5);
    calculator.observe(&book(1, 2.0, 3.0), 1_000, 1_100, 7, 11);
    calculator.observe(&book(2, 1.0, 4.0), 2_000, 2_100, 7, 11);

    let snapshot = calculator.snapshot(2_200, 5_000);
    assert_eq!(
        snapshot.metric("bid_depth_change_quote").unwrap().value,
        Some(-100.0)
    );
    assert_eq!(
        snapshot.metric("ask_depth_change_quote").unwrap().value,
        Some(101.0)
    );
    assert_eq!(
        snapshot.metric("cause_uncertainty").unwrap().value,
        Some(1.0)
    );
    assert!(snapshot.limitation.contains("cannot identify"));
}

#[test]
fn liquidity_capacity_loss_is_rolling_and_never_fabricates_full_history() {
    let mut calculator = LiquidityDynamicsCalculator::with_window(1, 10_000);
    for sequence in 1..=4_097 {
        calculator.observe(&book(sequence, 2.0, 3.0), sequence, sequence, 7, 11);
    }
    let saturated = calculator.snapshot(4_097, 5_000);
    assert!(saturated.quality.source_limited);
    assert!(saturated.quality.sample_coverage_bps < 10_000);

    calculator.observe(&book(4_098, 2.0, 3.0), 20_000, 20_000, 7, 11);
    let rolled = calculator.snapshot(20_000, 5_000);
    assert!(!rolled.quality.source_limited);
    assert_eq!(rolled.quality.sample_coverage_bps, 10_000);
    assert_eq!(rolled.quality.observation_span_us, 0);
}

#[test]
fn sustained_flow_pressure_counts_only_evictions_in_the_requested_window() {
    let mut flow = ExecutedFlowCalculator::new(100, 2);
    for sequence in 0..=1_000 {
        flow.observe(&trade(AggressorSide::Buy, sequence + 1, sequence));
    }
    let snapshot = flow.snapshot(1_000, 5_000);
    assert_eq!(snapshot.quality.sample_coverage_bps, 194);
    assert!(snapshot.quality.source_limited);
}

#[test]
fn context_discontinuity_revokes_authority_and_preserves_measured_freshness() {
    let settings = SettingsPort::new();
    let shared = settings
        .apply(SettingsCandidate::minimal("BTCUSDT"))
        .unwrap();
    let mut context = ContextAggregator::from_settings(Some(Arc::clone(&shared)));
    let mut market = book(1, 2.0, 3.0);
    market.last_receive_time_us = 4_999_877;
    context.sample_at(5_000_000, &market, None);
    market.last_receive_time_us = 14_999_877;
    let discontinuous = context.sample_at(15_000_000, &market, None);
    assert!(discontinuous.fast.missing_samples > 0);

    let mut stage = MarketEvidenceStage::from_settings(Some(shared));
    stage.apply(
        &MarketEvent::MarkPrice(MarkPriceEvent {
            symbol: "BTCUSDT".to_owned(),
            mark_price: 100.5,
            exchange_time_us: 15_000_000,
            received_time_us: 15_000_000,
        }),
        &market,
        &discontinuous,
    );
    let family = &stage.snapshot().volatility_activity;
    assert_eq!(family.authority, EvidenceAuthority::Unavailable);
    assert_eq!(family.quality.freshness_us, 123);
    assert!(!family.quality.sequence_continuous);
    assert!(
        family
            .limitation
            .contains("sequence continuity or loss lineage is incomplete")
    );
}

#[test]
fn derivatives_keep_missing_components_absent_instead_of_zero() {
    let mut calculator = DerivativesPressureCalculator::new(16, 1_000_000);
    calculator.observe_reference(&ReferencePriceEvent {
        source: identity(SourceVenue::FuturesPerpetual, 1, 1_000),
        mark_price: 101.0,
        index_price: Some(100.0),
        estimated_settle_price: None,
        funding_rate: Some(0.0001),
        next_funding_time_us: None,
    });

    let (derivatives, forced) = calculator.snapshot(1_200, 5_000, 5_000, 5_000);
    assert_eq!(
        derivatives
            .metric("open_interest_change_bps")
            .unwrap()
            .value,
        None
    );
    assert_eq!(forced.authority, EvidenceAuthority::Unavailable);
}

#[test]
fn delayed_open_interest_is_stale_and_retains_sample_semantics() {
    let mut calculator = DerivativesPressureCalculator::new(16, 1_000_000);
    calculator.observe_open_interest(&OpenInterestSample {
        source: identity(SourceVenue::FuturesPerpetual, 1, 1_000),
        open_interest_base: 123.0,
        requested_cadence_us: 5_000,
        observed_cadence_us: Some(20_000),
        rate_limited: false,
    });
    let (derivatives, _) = calculator.snapshot(20_000, 5_000, 5_000, 5_000);
    assert_eq!(derivatives.authority, EvidenceAuthority::Stale);
    assert!(derivatives.limitation.contains("sampled"));
    assert!(
        derivatives
            .limitation
            .contains("source freshness budget exceeded")
    );
}

fn book(sequence: u64, bid_quantity: f64, ask_quantity: f64) -> MarketStateSnapshot {
    let grid = InstrumentGrid::decimal_atoms();
    MarketStateSnapshot {
        symbol: "BTCUSDT".to_owned(),
        depth: BookDepth::L5,
        validity: BookValidity::Valid,
        last_update_id: sequence,
        last_exchange_time_us: sequence * 1_000,
        bids: vec![BookLevel {
            price: 100.0,
            quantity: bid_quantity,
        }]
        .into(),
        asks: vec![BookLevel {
            price: 101.0,
            quantity: ask_quantity,
        }]
        .into(),
        exact_bids: vec![
            grid.parse_exact_level("100", &bid_quantity.to_string())
                .unwrap(),
        ]
        .into(),
        exact_asks: vec![
            grid.parse_exact_level("101", &ask_quantity.to_string())
                .unwrap(),
        ]
        .into(),
        grid,
        gap_count: 0,
        update_count: sequence,
        ..MarketStateSnapshot::default()
    }
}

fn book_with_levels(sequence: u64, levels: usize) -> MarketStateSnapshot {
    let grid = InstrumentGrid::decimal_atoms();
    let exact_bids = (0..levels)
        .map(|offset| {
            grid.parse_exact_level(&(100 - offset).to_string(), "1")
                .unwrap()
        })
        .collect::<Vec<_>>();
    let exact_asks = (0..levels)
        .map(|offset| {
            grid.parse_exact_level(&(101 + offset).to_string(), "1")
                .unwrap()
        })
        .collect::<Vec<_>>();
    MarketStateSnapshot {
        symbol: "BTCUSDT".to_owned(),
        depth: BookDepth::L1,
        validity: BookValidity::Valid,
        source_generation: 1,
        last_update_id: sequence,
        last_exchange_time_us: sequence * 1_000,
        bids: exact_bids
            .iter()
            .map(|level| grid.level(level.price, level.quantity))
            .collect::<Vec<_>>()
            .into(),
        asks: exact_asks
            .iter()
            .map(|level| grid.level(level.price, level.quantity))
            .collect::<Vec<_>>()
            .into(),
        exact_bids: exact_bids.into(),
        exact_asks: exact_asks.into(),
        retained_bid_levels: levels,
        retained_ask_levels: levels,
        grid,
        update_count: sequence,
        ..MarketStateSnapshot::default()
    }
}
