use super::{super::ReferenceOwnerError, *};
use v2_market_observation::*;
use v2_runtime_core::{SettingsCandidate, SettingsPort};

fn settings() -> SharedSettingsSnapshot {
    let mut c = SettingsCandidate::minimal("BTCUSDT");
    c.observation_policy.executed_trade_bridge = true;
    c.observation_policy.reference_price_bridge = true;
    SettingsPort::new().apply(c).unwrap()
}
fn trade(
    s: &SharedSettingsSnapshot,
    market: MarketFamily,
    sequence: u64,
    time: u64,
) -> TypedObservation {
    let source = SourceIdentity::new(
        VenueId::Binance,
        market,
        PairIdentity::new("BTCUSDT").unwrap(),
        if market == MarketFamily::Spot {
            SourceRoute::SpotPublicTrade
        } else {
            SourceRoute::FuturesPublicTrade
        },
        IdentityProvenance::PayloadVerified,
        1,
        s.revision(),
        s.fingerprint(),
    );
    Observation::new(
        ObservationHeader::new(
            DataClass::DirectMarketEvent,
            ObservationFamily::ExecutedTrade,
            ProviderSampleIdentity::new(source, sequence, time, time).unwrap(),
            [],
        ),
        ObservationPayload::ExecutedTrade {
            side: TradeSide::Buy,
            price: 100.0 + sequence as f64,
            total_quantity: 1.0,
        },
    )
}

#[test]
fn actual_max_partial_acceptance_restores_advanced_domain_and_older_cache() {
    let s = settings();
    let mut owner = ReferenceOwner::new(&s).unwrap();
    owner
        .apply(trade(&s, MarketFamily::Spot, 1, 100), 100)
        .unwrap();
    let prior = owner.snapshot();
    // Drive the real final ordinal transition without claiming discarded history authentication.
    owner.next_admission_ordinal = u64::MAX;
    assert_eq!(
        owner.apply(trade(&s, MarketFamily::UsdM, 2, 101), 101),
        Err(ReferenceOwnerError::AdmissionOverflow)
    );
    assert_eq!(owner.snapshot(), prior);
    let state = ReferenceShellState::try_from((&owner, &s, 200)).unwrap();
    assert_eq!(
        state.domain.last_admission.unwrap().admission_ordinal,
        u64::MAX
    );
    let mut restored = ReferenceOwner::try_from((state.clone(), &s, 200)).unwrap();
    assert_eq!(
        restored.snapshot(),
        owner.snapshot(),
        "MAX overflow must retain the older published cache"
    );
    assert_eq!(
        ReferenceShellState::try_from((&restored, &s, 200)).unwrap(),
        state
    );
    let next = trade(&s, MarketFamily::Spot, 3, 102);
    assert_eq!(restored.apply(next, 102), owner.apply(next, 102));
    assert_eq!(
        ReferenceShellState::try_from((&restored, &s, 200)).unwrap(),
        ReferenceShellState::try_from((&owner, &s, 200)).unwrap()
    );
}

#[test]
fn nonfinite_cached_metric_is_rejected_independently_of_domain_state() {
    let s = settings();
    let mut r = ReferenceOwner::new(&s).unwrap();
    r.apply(trade(&s, MarketFamily::Spot, 1, 100), 100).unwrap();
    r.apply(trade(&s, MarketFamily::UsdM, 2, 101), 101).unwrap();
    let mut state = ReferenceShellState::try_from((&r, &s, 200)).unwrap();
    state
        .latest
        .as_mut()
        .unwrap()
        .spot_perpetual_basis
        .metric
        .value = Some(f64::INFINITY);
    assert!(
        ReferenceOwner::try_from((state, &s, 200)).is_err(),
        "cached metrics require finite values even if legacy reassessment can overflow"
    );
}

fn state(r: &ReferenceOwner, s: &SharedSettingsSnapshot, cut: u64) -> ReferenceShellState {
    ReferenceShellState::try_from((r, s, cut)).unwrap()
}
fn restored(r: &ReferenceOwner, s: &SharedSettingsSnapshot, cut: u64) -> ReferenceOwner {
    ReferenceOwner::try_from((state(r, s, cut), s, cut)).unwrap()
}
fn exact(a: &ReferenceOwner, b: &ReferenceOwner, s: &SharedSettingsSnapshot, cut: u64) {
    let x = state(a, s, cut);
    let y = state(b, s, cut);
    assert_eq!(x, y);
    for c in [x.latest, y.latest].into_iter().flatten() {
        if let Some(spot) = c.spot_trade {
            assert_eq!(
                spot.fact.quantity.to_bits(),
                a.latest
                    .unwrap()
                    .spot_trade
                    .unwrap()
                    .fact
                    .quantity
                    .to_bits()
            );
        }
    }
}
fn candidate(
    s: &SharedSettingsSnapshot,
    start: u64,
    n: u64,
    time: u64,
    value: f64,
) -> ProviderBasisCandidate {
    let mut identity = trade(s, MarketFamily::UsdM, n, start).header.sample;
    identity.source.route = SourceRoute::ProviderBasis;
    identity.receive_time_us = time;
    ProviderBasisCandidate {
        identity,
        contract_type: BasisContractType::Perpetual,
        period: ProviderBasisPeriod::FiveMinutes,
        period_start_us: start,
        index_price: 100.0,
        futures_price: 100.0 + value,
        absolute_basis: value,
        basis_rate: value / 100.0,
        annualized_basis_rate: Some(-0.0),
    }
}

#[test]
fn empty_and_counter_seeded_max_absent_cache_restore_without_fabricating_publication() {
    let s = settings();
    let mut r = ReferenceOwner::new(&s).unwrap();
    exact(&r, &restored(&r, &s, 100), &s, 100);
    r.next_admission_ordinal = u64::MAX;
    assert_eq!(
        r.apply(trade(&s, MarketFamily::Spot, 1, 100), 100),
        Err(ReferenceOwnerError::AdmissionOverflow)
    );
    assert!(r.snapshot().is_none());
    let mut b = restored(&r, &s, 200);
    exact(&r, &b, &s, 200);
    assert_eq!(r.on_timer(101), b.on_timer(101));
    exact(&r, &b, &s, 200);
}

#[test]
fn actual_provisional_future_end_retained_revision_and_max_confirmation_are_preserved() {
    let s = settings();
    let mut r = ReferenceOwner::new(&s).unwrap();
    for (n, value) in [(1, 1.0), (2, 2.0)] {
        r.apply_provider_candidate(candidate(&s, 0, n, 100 + n, value), 100 + n)
            .unwrap();
    }
    let mut x = state(&r, &s, 200);
    let latest = x.latest.unwrap();
    assert_eq!(
        latest.periods.latest.unwrap().provider_period_revision,
        Some(2)
    );
    assert!(
        latest
            .periods
            .latest_reconciliation
            .unwrap()
            .metric
            .observed_at_us
            > 200
    );
    exact(&r, &restored(&r, &s, 200), &s, 200);
    // Counter-seeded retained revision, not authenticated reconstruction of discarded history.
    for p in x.domain.periods.retained.iter_mut().flatten() {
        p.provider_period_revision = Some(u64::MAX);
    }
    x.latest
        .as_mut()
        .unwrap()
        .periods
        .latest
        .as_mut()
        .unwrap()
        .provider_period_revision = Some(u64::MAX);
    r = ReferenceOwner::try_from((x, &s, 200)).unwrap();
    let mut b = restored(&r, &s, 200);
    for (n, value) in [(3, 2.0), (4, 3.0)] {
        let input = candidate(&s, 0, n, 110 + n, value);
        assert_eq!(
            r.apply_provider_candidate(input, 110 + n),
            b.apply_provider_candidate(input, 110 + n)
        );
        exact(&r, &b, &s, 200);
    }
    assert_eq!(
        r.snapshot()
            .unwrap()
            .periods
            .latest
            .unwrap()
            .provider_period_revision,
        Some(u64::MAX)
    );
}

fn frozen(s: &SharedSettingsSnapshot) -> ReferenceOwner {
    let mut r = ReferenceOwner::new(s).unwrap();
    let end = ProviderBasisPeriod::FiveMinutes.duration_us();
    let mut spot = trade(s, MarketFamily::Spot, 1, end - 10);
    if let ObservationPayload::ExecutedTrade { total_quantity, .. } = &mut spot.payload {
        *total_quantity = -0.0;
    }
    r.apply(spot, end - 10).unwrap();
    r.apply(trade(s, MarketFamily::UsdM, 2, end - 9), end - 9)
        .unwrap();
    r.on_timer(end).unwrap().unwrap();
    r
}

#[test]
fn stored_checkpoint_inputs_idle_cut_next_timer_and_rejections_match_without_refresh() {
    let s = settings();
    let mut r = frozen(&s);
    let end = ProviderBasisPeriod::FiveMinutes.duration_us();
    r.apply(trade(&s, MarketFamily::Spot, 3, end + 1), end + 1)
        .unwrap();
    let mut b = restored(&r, &s, end * 5);
    exact(&r, &b, &s, end * 5);
    assert_ne!(
        r.snapshot().unwrap().spot_trade,
        r.snapshot().unwrap().periods.checkpoints[0].unwrap().spot
    );
    for timer in [end + 2, end * 2, end * 3] {
        assert_eq!(r.on_timer(timer), b.on_timer(timer));
        exact(&r, &b, &s, end * 5);
    }
    let older = trade(&s, MarketFamily::Spot, 4, end);
    assert_eq!(r.apply(older, end), b.apply(older, end));
    exact(&r, &b, &s, end * 5);
}

#[test]
fn signed_zero_conflict_in_same_admission_is_rejected_without_normalizing_actual_rows() {
    let s = settings();
    let r = frozen(&s);
    let cut = 600_000_000;
    exact(&r, &restored(&r, &s, cut), &s, cut);
    let mut x = state(&r, &s, cut);
    assert_eq!(
        x.latest
            .unwrap()
            .spot_trade
            .unwrap()
            .fact
            .quantity
            .to_bits(),
        (-0.0f64).to_bits()
    );
    x.latest.as_mut().unwrap().periods.checkpoints[0]
        .as_mut()
        .unwrap()
        .spot
        .as_mut()
        .unwrap()
        .fact
        .quantity = 0.0;
    assert!(ReferenceOwner::try_from((x, &s, cut)).is_err());
}

#[test]
fn outside_retention_cache_keeps_latest_selected_period_instead_of_last_admission() {
    let s = settings();
    let mut r = ReferenceOwner::new(&s).unwrap();
    let period = ProviderBasisPeriod::FiveMinutes.duration_us();
    for n in 0..4 {
        r.apply_provider_candidate(
            candidate(&s, n * period, n + 1, n * period + 100, n as f64),
            n * period + 100,
        )
        .unwrap();
    }
    r.apply_provider_candidate(candidate(&s, 0, 5, 1_000_000_000, 0.0), 1_000_000_000)
        .unwrap();
    let cache = r.snapshot().unwrap();
    assert!(
        cache.periods.latest.unwrap().admission.admission_ordinal
            < cache.latest_admission.unwrap().admission_ordinal
    );
    let mut b = restored(&r, &s, 2_000_000_000);
    let next = candidate(&s, 0, 6, 1_000_000_100, 0.0);
    assert_eq!(
        r.apply_provider_candidate(next, 1_000_000_100),
        b.apply_provider_candidate(next, 1_000_000_100)
    );
    exact(&r, &b, &s, 2_000_000_000);
}

#[test]
fn forged_cached_checkpoint_metadata_input_identity_and_full_scope_fail_closed() {
    let s = settings();
    let r = frozen(&s);
    let cut = 600_000_000;
    let good = state(&r, &s, cut);
    type Mutate = fn(&mut ReferenceShellState);
    for mutate in [
        |x: &mut ReferenceShellState| x.schema_version += 1,
        |x| x.stale_after_us += 1,
        |x| x.next_admission_ordinal = 0,
        |x| x.latest = None,
        |x| x.latest.as_mut().unwrap().schema_version += 1,
        |x| x.latest.as_mut().unwrap().periods.published_at_us += 1,
        |x| {
            x.latest
                .as_mut()
                .unwrap()
                .spot_perpetual_basis
                .reference_input
                .as_mut()
                .unwrap()
                .source
                .settings_revision += 1
        },
        |x| {
            x.latest
                .as_mut()
                .unwrap()
                .spot_trade
                .as_mut()
                .unwrap()
                .fact
                .identity
                .source
                .market_family = MarketFamily::CoinM
        },
        |x| {
            x.latest
                .as_mut()
                .unwrap()
                .spot_trade
                .as_mut()
                .unwrap()
                .fact
                .quantity = f64::NAN
        },
        |x| {
            x.latest.as_mut().unwrap().periods.checkpoints[0]
                .as_mut()
                .unwrap()
                .period_end_us += 1
        },
        |x| x.latest.as_mut().unwrap().periods.retained_checkpoints += 1,
        |x| {
            x.latest
                .as_mut()
                .unwrap()
                .latest_admission
                .as_mut()
                .unwrap()
                .admission_ordinal = x.next_admission_ordinal
        },
        |x| {
            x.latest
                .as_mut()
                .unwrap()
                .spot_trade
                .as_mut()
                .unwrap()
                .fact
                .limitations = LimitationSet::from_bits(1 << 63)
        },
    ] as [Mutate; 13]
    {
        let mut bad = good.clone();
        mutate(&mut bad);
        assert!(ReferenceOwner::try_from((bad, &s, cut)).is_err());
    }
    assert!(ReferenceOwner::try_from((good.clone(), &s, 1)).is_err());
    let mut changed = s.candidate().clone();
    changed.observation_policy.reference_queue_capacity += 1;
    let changed = SettingsPort::new().apply(changed).unwrap();
    assert!(ReferenceOwner::try_from((good, &changed, cut)).is_err());
}

#[test]
fn malformed_provisional_reconciliation_and_provider_flags_fail_without_requiring_revision_one() {
    let s = settings();
    let mut r = ReferenceOwner::new(&s).unwrap();
    r.apply_provider_candidate(candidate(&s, 1, 1, 100, -0.0), 100)
        .unwrap();
    let good = state(&r, &s, 200);
    type Mutate = fn(&mut ReferenceObservationSnapshot);
    for mutate in [
        |c: &mut ReferenceObservationSnapshot| {
            c.periods.latest.as_mut().unwrap().provider_period_revision = Some(0)
        },
        |c| c.periods.latest.as_mut().unwrap().is_new_value = false,
        |c| c.periods.latest.as_mut().unwrap().closed_at_confirmation = true,
        |c| c.periods.latest_reconciliation = None,
        |c| {
            c.periods
                .latest_reconciliation
                .as_mut()
                .unwrap()
                .metric
                .value = Some(0.0)
        },
        |c| {
            c.periods
                .latest_reconciliation
                .as_mut()
                .unwrap()
                .metric
                .identity
                .unit = v2_runtime_core::MeasurementUnit::Fraction
        },
        |c| {
            c.periods
                .latest_reconciliation
                .as_mut()
                .unwrap()
                .metric
                .observed_at_us += 1
        },
        |c| {
            c.periods
                .latest_reconciliation
                .as_mut()
                .unwrap()
                .provider_input
                .as_mut()
                .unwrap()
                .provider_sequence += 1
        },
    ] as [Mutate; 8]
    {
        let mut bad = good.clone();
        mutate(bad.latest.as_mut().unwrap());
        assert!(ReferenceOwner::try_from((bad, &s, 200)).is_err());
    }
}

#[test]
fn shell_state_is_fixed_and_keeps_same_full_settings_handle() {
    assert!(std::mem::size_of::<ReferenceShellState>() < 16384);
    let s = settings();
    let r = ReferenceOwner::new(&s).unwrap();
    let x = state(&r, &s, 100);
    assert!(std::sync::Arc::ptr_eq(&x.settings, &s));
    assert_eq!(x.next_admission_ordinal, 1);
}

#[test]
fn all_reference_price_bundle_policy_and_quality_slots_keep_raw_values_and_max_counters() {
    let s = settings();
    let mut r = ReferenceOwner::new(&s).unwrap();
    let mut bundle = trade(&s, MarketFamily::UsdM, 1, 100);
    bundle.header.family = ObservationFamily::ReferencePrice;
    bundle.header.data_class = DataClass::ProviderAggregateSample;
    bundle.header.sample.source.route = SourceRoute::MarkPrice;
    bundle.payload = ObservationPayload::ReferencePrice {
        mark_price: 100.0,
        index_price: Some(101.0),
        estimated_settle_price: Some(102.0),
        funding_rate: Some(-0.0),
        next_funding_time_us: Some(u64::MAX),
    };
    r.apply(bundle, 100).unwrap();
    let mut policy = bundle;
    policy.header.family = ObservationFamily::FundingPolicy;
    policy.header.sample.source.route = SourceRoute::FundingPolicy;
    policy.header.sample.event_time_us = 110;
    policy.header.sample.receive_time_us = 110;
    policy.payload = ObservationPayload::FundingPolicy {
        adjusted_rate_cap: 0.1,
        adjusted_rate_floor: -0.1,
        funding_interval_hours: 8,
    };
    r.apply(policy, 110).unwrap();
    for (family, route, time) in [
        (
            ObservationFamily::FundingPolicy,
            SourceRoute::FundingPolicy,
            120,
        ),
        (
            ObservationFamily::ProviderBasis,
            SourceRoute::ProviderBasis,
            130,
        ),
    ] {
        let mut identity = bundle.header.sample;
        identity.source.route = route;
        identity.event_time_us = time;
        identity.receive_time_us = time;
        let q = ReferenceSourceQuality {
            family,
            identity,
            state: SampledSourceState::Healthy,
            reason: SampledSourceReason::None,
            requests: u64::MAX,
            provider_weight: u64::MAX,
            rate_limits: u64::MAX,
            queue_depth: 1,
            queue_high_water: usize::MAX,
            dropped_outputs: u64::MAX,
            backoff_us: u64::MAX,
            limitations: LimitationSet::default(),
        };
        let observation = Observation::new(
            ObservationHeader::new(DataClass::QualityMetadata, family, identity, []),
            ObservationPayload::ReferenceSourceQuality(q),
        );
        r.apply(observation, time).unwrap();
    }
    let mut b = restored(&r, &s, 200);
    exact(&r, &b, &s, 200);
    assert_eq!(
        b.snapshot()
            .unwrap()
            .current_funding
            .unwrap()
            .fact
            .funding_rate
            .unwrap()
            .to_bits(),
        (-0.0f64).to_bits()
    );
    let mut bad = state(&r, &s, 200);
    bad.latest.as_mut().unwrap().funding_policy_quality =
        bad.latest.unwrap().provider_basis_quality;
    assert!(ReferenceOwner::try_from((bad, &s, 200)).is_err());
    let mut next = bundle;
    next.header.sample.event_time_us = 140;
    next.header.sample.receive_time_us = 140;
    assert_eq!(r.apply(next, 140), b.apply(next, 140));
    exact(&r, &b, &s, 200);
}

#[test]
fn actual_closed_reconciliation_available_missing_boundary_and_overflow_branches_restore() {
    let s = settings();
    let period = ProviderBasisPeriod::FiveMinutes.duration_us();
    for overflow in [false, true] {
        let mut r = frozen(&s);
        let time = period + s.candidate().max_cross_source_skew_us + 1;
        let mut input = candidate(&s, 0, 3, time, 1.0);
        if overflow {
            input.basis_rate = f64::MAX;
        }
        r.apply_provider_candidate(input, time).unwrap();
        let recon = r.snapshot().unwrap().periods.latest_reconciliation.unwrap();
        assert_eq!(recon.metric.value.is_none(), overflow);
        assert_eq!(
            recon
                .metric
                .limitations
                .contains(LimitationCode::ArithmeticOverflow),
            overflow
        );
        let mut b = restored(&r, &s, period * 6);
        exact(&r, &b, &s, period * 6);
        assert_eq!(r.on_timer(period * 5), b.on_timer(period * 5));
        exact(&r, &b, &s, period * 6);
        assert!(
            r.snapshot()
                .unwrap()
                .periods
                .latest_reconciliation
                .unwrap()
                .metric
                .limitations
                .contains(LimitationCode::NotComparablePeriod)
        );
        exact(&r, &restored(&r, &s, period * 6), &s, period * 6);
    }
}

#[test]
fn older_cache_cannot_contradict_a_same_admission_fact_still_held_by_advanced_domain() {
    let s = settings();
    let mut r = ReferenceOwner::new(&s).unwrap();
    r.apply(trade(&s, MarketFamily::Spot, 1, 100), 100).unwrap();
    r.next_admission_ordinal = u64::MAX;
    assert_eq!(
        r.apply(trade(&s, MarketFamily::UsdM, 2, 101), 101),
        Err(ReferenceOwnerError::AdmissionOverflow)
    );
    let mut x = state(&r, &s, 200);
    // The cached one-sided assessment stays unavailable; only shared factual content conflicts.
    x.latest
        .as_mut()
        .unwrap()
        .spot_trade
        .as_mut()
        .unwrap()
        .fact
        .price += 1.0;
    assert!(
        ReferenceOwner::try_from((x, &s, 200)).is_err(),
        "independent old cache must not rewrite a still-held admission's payload"
    );
}

#[test]
fn ordinary_success_cannot_roll_back_to_a_genuine_older_publication() {
    let s = settings();
    let mut r = ReferenceOwner::new(&s).unwrap();
    r.apply(trade(&s, MarketFamily::Spot, 1, 100), 100).unwrap();
    let old = r.snapshot();
    exact(&r, &restored(&r, &s, 200), &s, 200);
    r.apply(trade(&s, MarketFamily::UsdM, 2, 101), 101).unwrap();
    exact(&r, &restored(&r, &s, 200), &s, 200);
    let mut x = state(&r, &s, 200);
    x.latest = old;
    assert!(
        ReferenceOwner::try_from((x, &s, 200)).is_err(),
        "old publication is a MAX-only completed-owner exception"
    );
}

#[test]
fn signed_zero_cache_domain_conflicts_reject_at_ordinary_and_max_frontiers() {
    let s = settings();
    for max in [false, true] {
        let mut r = ReferenceOwner::new(&s).unwrap();
        let mut first = trade(&s, MarketFamily::Spot, 1, 100);
        if let ObservationPayload::ExecutedTrade { total_quantity, .. } = &mut first.payload {
            *total_quantity = -0.0;
        }
        r.apply(first, 100).unwrap();
        if max {
            r.next_admission_ordinal = u64::MAX;
        }
        let result = r.apply(trade(&s, MarketFamily::UsdM, 2, 101), 101);
        if max {
            assert_eq!(result, Err(ReferenceOwnerError::AdmissionOverflow));
        } else {
            assert!(result.is_ok());
        }
        exact(&r, &restored(&r, &s, 200), &s, 200);
        let mut x = state(&r, &s, 200);
        x.latest
            .as_mut()
            .unwrap()
            .spot_trade
            .as_mut()
            .unwrap()
            .fact
            .quantity = 0.0;
        assert!(
            ReferenceOwner::try_from((x, &s, 200)).is_err(),
            "same-admission signed-zero payload conflict, MAX={max}"
        );
    }
}
