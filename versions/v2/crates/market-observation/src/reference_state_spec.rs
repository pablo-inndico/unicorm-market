use super::*;

fn source(family: MarketFamily, route: SourceRoute) -> SourceIdentity {
    SourceIdentity::new(
        VenueId::Binance,
        family,
        PairIdentity::new("BTCUSDT").expect("pair"),
        route,
        IdentityProvenance::PayloadVerified,
        1,
        11,
        13,
    )
}

fn identity(
    family: MarketFamily,
    route: SourceRoute,
    sequence: u64,
    event_time_us: u64,
    receive_time_us: u64,
) -> ProviderSampleIdentity {
    ProviderSampleIdentity::new(
        source(family, route),
        sequence,
        event_time_us,
        receive_time_us,
    )
    .expect("identity")
}

fn reducer() -> ReferenceObservationReducer {
    ReferenceObservationReducer::new(
        11,
        13,
        PairIdentity::new("BTCUSDT").expect("pair"),
        DivergencePolicy::new(300_000_000, 20).expect("divergence policy"),
        ProviderBasisPolicy::new(300_000_000, 20).expect("provider policy"),
    )
}

#[test]
fn empty_observation_snapshot_keeps_reference_extension_absent() {
    let snapshot = ObservationSnapshot::empty(11, 13, 1_000);
    assert_eq!(snapshot.reference, None);
}

#[test]
fn reference_admission_rejects_time_regression_without_mutation_but_allows_equal_time() {
    let mut state = reducer();
    let fact = |sequence| {
        ReferenceFact::PerpetualTrade(PerpetualTradePriceFact {
            identity: identity(
                MarketFamily::UsdM,
                SourceRoute::FuturesPublicTrade,
                sequence,
                10,
                20,
            ),
            side: TradeSide::Buy,
            price: 100.0,
            quantity: 1.0,
            limitations: LimitationSet::default(),
        })
    };
    state
        .accept_fact(fact(1), ReferenceAdmission::new(100, 1).unwrap())
        .unwrap();
    let before = state;
    assert_eq!(
        state.accept_fact(fact(2), ReferenceAdmission::new(99, 2).unwrap()),
        Err(ReferenceStateError::NonCausal),
    );
    assert_eq!(state, before, "rejection must preserve the entire reducer");
    let equal_time = ReferenceAdmission::new(100, 2).unwrap();
    state.accept_fact(fact(2), equal_time).unwrap();
    let snapshot = state.snapshot(100);
    assert_eq!(snapshot.latest_admission, Some(equal_time));
    let perpetual = snapshot.perpetual_trade.unwrap();
    assert_eq!(perpetual.admission, equal_time);
    assert_eq!(perpetual.fact.identity.provider_sequence, 2);
}

#[test]
fn reference_state_preserves_facts_metrics_settings_and_live_replay_equality() {
    let end = 900_000_000;
    let spot = SpotTradePriceFact {
        identity: identity(
            MarketFamily::Spot,
            SourceRoute::SpotPublicTrade,
            1,
            end - 10,
            end - 8,
        ),
        side: TradeSide::Buy,
        price: 60_000.0,
        quantity: 1.0,
        limitations: LimitationSet::default(),
    };
    let perpetual = PerpetualTradePriceFact {
        identity: identity(
            MarketFamily::UsdM,
            SourceRoute::FuturesPublicTrade,
            2,
            end - 9,
            end - 7,
        ),
        side: TradeSide::Buy,
        price: 60_030.0,
        quantity: 1.0,
        limitations: LimitationSet::default(),
    };
    let spot_admission = ReferenceAdmission::new(end - 6, 1).expect("spot admission");
    let perpetual_admission = ReferenceAdmission::new(end - 5, 2).expect("perpetual admission");
    let mut live = reducer();
    live.accept_fact(ReferenceFact::SpotTrade(spot), spot_admission)
        .expect("spot accepted");
    live.accept_fact(
        ReferenceFact::PerpetualTrade(perpetual),
        perpetual_admission,
    )
    .expect("perpetual accepted");
    live.on_timer(end).expect("timer");

    let snapshot = live.snapshot(end);
    assert_eq!(snapshot.schema_version, 1);
    assert_eq!(snapshot.settings_revision, 11);
    assert_eq!(snapshot.settings_fingerprint, 13);
    assert_eq!(snapshot.spot_trade.expect("spot").admission, spot_admission);
    assert_eq!(
        snapshot.perpetual_trade.expect("perpetual").admission,
        perpetual_admission
    );
    assert!(snapshot.spot_perpetual_basis.metric.value.is_some());
    assert_eq!(snapshot.periods.retained_checkpoints, 1);

    let mut replay = reducer();
    replay
        .accept_fact(ReferenceFact::SpotTrade(spot), spot_admission)
        .expect("spot replays");
    replay
        .accept_fact(
            ReferenceFact::PerpetualTrade(perpetual),
            perpetual_admission,
        )
        .expect("perpetual replays");
    replay.on_timer(end).expect("timer replays");
    assert_eq!(replay.snapshot(end), snapshot);
}

#[test]
fn reference_state_rejects_a_fact_from_another_settings_identity() {
    let mut reducer = reducer();
    let mut fact = MarkPriceFact {
        identity: identity(MarketFamily::UsdM, SourceRoute::MarkPrice, 1, 10, 11),
        price: 60_000.0,
    };
    fact.identity.source.settings_revision = 12;

    let error = reducer
        .accept_fact(
            ReferenceFact::Mark(fact),
            ReferenceAdmission::new(12, 1).expect("admission"),
        )
        .expect_err("settings mismatch fails closed");

    assert_eq!(error, ReferenceStateError::SettingsMismatch);
}

#[test]
fn reference_state_rejects_quality_whose_route_does_not_match_its_family() {
    let reason = SampledSourceReason::RateLimited;
    let quality = ReferenceSourceQuality {
        family: ObservationFamily::FundingPolicy,
        identity: identity(MarketFamily::UsdM, SourceRoute::ProviderBasis, 1, 10, 11),
        state: SampledSourceState::RateLimited,
        reason,
        requests: 1,
        provider_weight: 0,
        rate_limits: 1,
        queue_depth: 0,
        queue_high_water: 0,
        dropped_outputs: 0,
        backoff_us: 100,
        limitations: reason.limitations(),
    };
    let error = reducer()
        .accept_source_quality(quality, ReferenceAdmission::new(12, 1).expect("admission"))
        .expect_err("quality route mismatch fails closed");
    assert_eq!(error, ReferenceStateError::InvalidFact);
}

#[test]
fn source_quality_rejects_reasons_owned_by_another_operational_state() {
    for reason in [
        SampledSourceReason::RateLimited,
        SampledSourceReason::OutputSaturated,
    ] {
        let quality = ReferenceSourceQuality {
            family: ObservationFamily::FundingPolicy,
            identity: identity(MarketFamily::UsdM, SourceRoute::FundingPolicy, 1, 10, 11),
            state: SampledSourceState::Unavailable,
            reason,
            requests: 1,
            provider_weight: 0,
            rate_limits: 1,
            queue_depth: 0,
            queue_high_water: 0,
            dropped_outputs: 0,
            backoff_us: 100,
            limitations: reason.limitations(),
        };
        assert!(
            !quality.is_semantically_valid(),
            "{reason:?} belongs to its dedicated operational state"
        );
    }
}
