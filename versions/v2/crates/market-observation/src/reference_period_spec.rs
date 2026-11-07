use super::*;

fn provider_basis_candidate(
    period_start_us: u64,
    receive_time_us: u64,
    provider_sequence: u64,
) -> ProviderBasisCandidate {
    ProviderBasisCandidate {
        identity: sample_identity(
            MarketFamily::UsdM,
            SourceRoute::ProviderBasis,
            provider_sequence,
            period_start_us,
            receive_time_us,
        ),
        contract_type: BasisContractType::Perpetual,
        period: ProviderBasisPeriod::FiveMinutes,
        period_start_us,
        index_price: 60_000.0,
        futures_price: 60_030.0,
        absolute_basis: 30.0,
        basis_rate: 0.0005,
        annualized_basis_rate: Some(0.05256),
    }
}

fn sample_identity(
    family: MarketFamily,
    route: SourceRoute,
    sequence: u64,
    event_time_us: u64,
    receive_time_us: u64,
) -> ProviderSampleIdentity {
    let source = SourceIdentity::new(
        VenueId::Binance,
        family,
        PairIdentity::new("BTCUSDT").expect("valid pair"),
        route,
        IdentityProvenance::PayloadVerified,
        7,
        11,
        13,
    );
    ProviderSampleIdentity::new(source, sequence, event_time_us, receive_time_us)
        .expect("causal provider sample")
}

fn accept_period(
    reducer: &mut ProviderBasisPeriodReducer,
    period_start_us: u64,
    provider_sequence: u64,
    admission_ordinal: u64,
) -> ProviderBasisSample {
    let receive_time_us = period_start_us + ProviderBasisPeriod::FiveMinutes.duration_us();
    reducer
        .accept(
            provider_basis_candidate(period_start_us, receive_time_us, provider_sequence),
            ReferenceAdmission::new(receive_time_us, admission_ordinal).expect("valid admission"),
        )
        .expect("period is accepted")
}

fn spot_fact(event_time_us: u64, receive_time_us: u64, sequence: u64) -> SpotTradePriceFact {
    SpotTradePriceFact {
        identity: sample_identity(
            MarketFamily::Spot,
            SourceRoute::SpotPublicTrade,
            sequence,
            event_time_us,
            receive_time_us,
        ),
        side: TradeSide::Buy,
        price: 60_000.0,
        quantity: 1.0,
        limitations: LimitationSet::default(),
    }
}

fn perpetual_fact(
    event_time_us: u64,
    receive_time_us: u64,
    sequence: u64,
) -> PerpetualTradePriceFact {
    PerpetualTradePriceFact {
        identity: sample_identity(
            MarketFamily::UsdM,
            SourceRoute::FuturesPublicTrade,
            sequence,
            event_time_us,
            receive_time_us,
        ),
        side: TradeSide::Buy,
        price: 60_030.0,
        quantity: 1.0,
        limitations: LimitationSet::default(),
    }
}

fn period_policy(skew_us: u64) -> ProviderBasisPolicy {
    ProviderBasisPolicy::new(300_000_000, skew_us).expect("valid period policy")
}

#[test]
fn equal_provider_tuple_closes_at_exact_boundary_without_new_value_revision() {
    let period_start_us = 600_000_000;
    let period_end_us = 900_000_000;
    let skew_us = 20;
    let first_receive_us = period_end_us + skew_us - 1;
    let closure_receive_us = period_end_us + skew_us;
    let policy = period_policy(skew_us);
    let mut live = ProviderBasisPeriodReducer::new(policy);

    let provisional = live
        .accept(
            provider_basis_candidate(period_start_us, first_receive_us, 12),
            ReferenceAdmission::new(first_receive_us + 1, 1).expect("first admission"),
        )
        .expect("first canonical tuple is accepted");
    assert_eq!(provisional.provider_period_revision, Some(1));
    assert_eq!(
        provisional.record_kind,
        ProviderBasisRecordKind::ValueRevision
    );
    assert!(provisional.is_new_value);
    assert!(!provisional.closed_at_confirmation);
    assert!(
        provisional
            .limitations
            .contains(LimitationCode::ProvisionalProviderPeriod)
    );

    let confirmation = live
        .accept(
            provider_basis_candidate(period_start_us, closure_receive_us, 13),
            ReferenceAdmission::new(closure_receive_us + 1, 2).expect("second admission"),
        )
        .expect("equal tuple confirms the exact closure boundary");
    assert_eq!(confirmation.provider_period_revision, Some(1));
    assert_eq!(
        confirmation.record_kind,
        ProviderBasisRecordKind::SameValueConfirmation
    );
    assert!(!confirmation.is_new_value);
    assert!(confirmation.closed_at_confirmation);
    assert!(
        !confirmation
            .limitations
            .contains(LimitationCode::ProvisionalProviderPeriod)
    );

    let live_snapshot = live.snapshot(closure_receive_us + 1);
    let mut replay = ProviderBasisPeriodReducer::new(policy);
    replay
        .apply_persisted(provisional)
        .expect("provisional record replays causally");
    replay
        .apply_persisted(confirmation)
        .expect("same-value confirmation replays causally");
    assert_eq!(replay.snapshot(closure_receive_us + 1), live_snapshot);
    assert_eq!(live_snapshot.retained_periods, 1);
    assert_eq!(
        live_snapshot.latest.expect("latest provider period"),
        confirmation
    );
}

#[test]
fn changed_provider_tuple_increments_the_period_value_revision() {
    let mut reducer = ProviderBasisPeriodReducer::new(period_policy(0));
    let period_start_us = 600_000_000;
    let first = accept_period(&mut reducer, period_start_us, 12, 1);
    let mut changed = provider_basis_candidate(period_start_us, 900_000_001, 13);
    changed.futures_price = 60_031.0;
    changed.absolute_basis = 31.0;

    let revised = reducer
        .accept(
            changed,
            ReferenceAdmission::new(900_000_002, 2).expect("second admission"),
        )
        .expect("changed tuple is accepted");

    assert_eq!(first.provider_period_revision, Some(1));
    assert_eq!(revised.provider_period_revision, Some(2));
    assert_eq!(revised.record_kind, ProviderBasisRecordKind::ValueRevision);
    assert!(revised.is_new_value);
}

#[test]
fn periods_outside_the_three_period_retention_are_audit_only() {
    let mut reducer = ProviderBasisPeriodReducer::new(period_policy(0));
    accept_period(&mut reducer, 300_000_000, 1, 1);
    accept_period(&mut reducer, 600_000_000, 2, 2);
    let latest = accept_period(&mut reducer, 900_000_000, 3, 3);

    let outside = reducer
        .accept(
            provider_basis_candidate(0, 1_200_000_001, 4),
            ReferenceAdmission::new(1_200_000_002, 4).expect("fourth admission"),
        )
        .expect("outside-retention tuple remains auditable");

    assert_eq!(
        outside.record_kind,
        ProviderBasisRecordKind::OutsideRetentionAudit
    );
    assert_eq!(outside.provider_period_revision, None);
    assert!(!outside.is_new_value);
    assert!(
        outside
            .limitations
            .contains(LimitationCode::ProviderPeriodOutsideRetention)
    );
    let snapshot = reducer.snapshot(1_200_000_002);
    assert_eq!(snapshot.retained_periods, 3);
    assert_eq!(snapshot.latest, Some(latest));
}

#[test]
fn admission_ordinal_is_strict_across_distinct_periods() {
    let mut reducer = ProviderBasisPeriodReducer::new(period_policy(0));
    accept_period(&mut reducer, 300_000_000, 1, 2);

    let error = reducer
        .accept(
            provider_basis_candidate(600_000_000, 900_000_000, 2),
            ReferenceAdmission::new(900_000_000, 2).expect("syntactically valid admission"),
        )
        .expect_err("an owner-local ordinal cannot repeat");

    assert_eq!(error, ProviderBasisPeriodError::NonCausal);
}

#[test]
fn closure_time_overflow_fails_closed() {
    let mut reducer = ProviderBasisPeriodReducer::new(period_policy(u64::MAX));
    let candidate = provider_basis_candidate(0, 1, 1);
    let error = reducer
        .accept(
            candidate,
            ReferenceAdmission::new(1, 1).expect("valid admission"),
        )
        .expect_err("overflow cannot invent closure state");

    assert_eq!(error, ProviderBasisPeriodError::ArithmeticOverflow);
}

#[test]
fn first_post_boundary_input_freezes_the_prior_spot_perpetual_pair() {
    let period_start_us = 600_000_000;
    let period_end_us = 900_000_000;
    let mut live = ProviderBasisPeriodReducer::new(period_policy(20));
    let spot = spot_fact(period_end_us - 10, period_end_us - 8, 10);
    let perpetual = perpetual_fact(period_end_us - 9, period_end_us - 7, 11);
    let spot_admission = ReferenceAdmission::new(period_end_us - 6, 1).expect("spot admission");
    let perpetual_admission =
        ReferenceAdmission::new(period_end_us - 5, 2).expect("perpetual admission");

    live.accept_spot(spot, spot_admission)
        .expect("spot accepted");
    live.accept_perpetual(perpetual, perpetual_admission)
        .expect("perpetual accepted");
    let provider = live
        .accept(
            provider_basis_candidate(period_start_us, period_end_us + 20, 12),
            ReferenceAdmission::new(period_end_us + 21, 3).expect("provider admission"),
        )
        .expect("provider accepted");

    let checkpoint = live.snapshot(period_end_us + 21).checkpoints[0]
        .expect("the exact prior boundary is frozen");
    assert_eq!(checkpoint.period_end_us, period_end_us);
    assert_eq!(checkpoint.spot.expect("spot input").fact, spot);
    assert_eq!(
        checkpoint.perpetual.expect("perpetual input").fact,
        perpetual
    );
    assert_eq!(checkpoint.basis.metric.observed_at_us, period_end_us);
    let basis_bps = checkpoint.basis.metric.value.expect("authoritative basis");
    assert!((basis_bps - 5.0).abs() < 1e-9);
    let reconciliation = live
        .snapshot(period_end_us + 21)
        .latest_reconciliation
        .expect("closed provider period is reconciled");
    assert_eq!(reconciliation.provider_input, Some(provider.identity));
    assert_eq!(reconciliation.spot_input, Some(spot.identity));
    assert_eq!(reconciliation.perpetual_input, Some(perpetual.identity));
    let difference = reconciliation
        .metric
        .value
        .expect("reconciliation is authoritative");
    assert!(difference.abs() < 1e-9);

    let mut replay = ProviderBasisPeriodReducer::new(period_policy(20));
    replay
        .accept_spot(spot, spot_admission)
        .expect("spot replays");
    replay
        .accept_perpetual(perpetual, perpetual_admission)
        .expect("perpetual replays");
    replay.apply_persisted(provider).expect("provider replays");
    assert_eq!(
        replay.snapshot(period_end_us + 21),
        live.snapshot(period_end_us + 21)
    );
}

#[test]
fn timer_at_the_boundary_freezes_the_same_checkpoint_without_future_input() {
    let period_end_us = 900_000_000;
    let mut reducer = ProviderBasisPeriodReducer::new(period_policy(20));
    reducer
        .accept_spot(
            spot_fact(period_end_us - 10, period_end_us - 8, 10),
            ReferenceAdmission::new(period_end_us - 6, 1).expect("spot admission"),
        )
        .expect("spot accepted");
    reducer
        .accept_perpetual(
            perpetual_fact(period_end_us - 9, period_end_us - 7, 11),
            ReferenceAdmission::new(period_end_us - 5, 2).expect("perpetual admission"),
        )
        .expect("perpetual accepted");

    reducer
        .on_timer(period_end_us)
        .expect("boundary timer closes");

    let snapshot = reducer.snapshot(period_end_us);
    assert_eq!(snapshot.retained_checkpoints, 1);
    assert_eq!(
        snapshot.checkpoints[0]
            .expect("timer checkpoint")
            .period_end_us,
        period_end_us
    );
}
