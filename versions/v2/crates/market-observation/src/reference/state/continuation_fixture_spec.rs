use super::*;
use crate::*;
use v2_runtime_core::{SettingsCandidate, SettingsPort};

pub(super) const PERIOD: u64 = 300_000_000;
pub(super) const CUT: u64 = 2_000_000_000;
pub(super) fn settings() -> SharedSettingsSnapshot {
    SettingsPort::new()
        .apply(SettingsCandidate::minimal("BTCUSDT"))
        .unwrap()
}
pub(super) fn reducer(s: &SharedSettingsSnapshot) -> ReferenceObservationReducer {
    let c = s.candidate();
    ReferenceObservationReducer::new(
        s.revision(),
        s.fingerprint(),
        PairIdentity::new(s.pair().as_str()).unwrap(),
        DivergencePolicy::new(c.stale_after_us, c.max_cross_source_skew_us).unwrap(),
        ProviderBasisPolicy::new(c.stale_after_us, c.max_cross_source_skew_us).unwrap(),
    )
}
pub(super) fn candidate(
    s: &SharedSettingsSnapshot,
    start: u64,
    sequence: u64,
    received: u64,
    value: f64,
) -> ProviderBasisCandidate {
    ProviderBasisCandidate {
        identity: ProviderSampleIdentity::new(
            SourceIdentity::new(
                VenueId::Binance,
                MarketFamily::UsdM,
                PairIdentity::new(s.pair().as_str()).unwrap(),
                SourceRoute::ProviderBasis,
                IdentityProvenance::PayloadVerified,
                1,
                s.revision(),
                s.fingerprint(),
            ),
            sequence,
            start,
            received,
        )
        .unwrap(),
        contract_type: BasisContractType::Perpetual,
        period: ProviderBasisPeriod::FiveMinutes,
        period_start_us: start,
        index_price: 100.0,
        futures_price: 100.0 + value,
        absolute_basis: value,
        basis_rate: value / 100.0,
        annualized_basis_rate: Some(0.1),
    }
}

pub(super) fn identity(
    s: &SharedSettingsSnapshot,
    market: MarketFamily,
    route: SourceRoute,
    seq: u64,
    time: u64,
) -> ProviderSampleIdentity {
    ProviderSampleIdentity::new(
        SourceIdentity::new(
            VenueId::Binance,
            market,
            PairIdentity::new(s.pair().as_str()).unwrap(),
            route,
            IdentityProvenance::PayloadVerified,
            1,
            s.revision(),
            s.fingerprint(),
        ),
        seq,
        time,
        time + 1,
    )
    .unwrap()
}

pub(super) fn full(s: &SharedSettingsSnapshot) -> ReferenceObservationReducer {
    let mut r = reducer(s);
    r.accept_fact(
        ReferenceFact::SpotTrade(SpotTradePriceFact {
            identity: identity(
                s,
                MarketFamily::Spot,
                SourceRoute::SpotPublicTrade,
                1,
                PERIOD - 2_000_000,
            ),
            side: TradeSide::Buy,
            price: 100.0,
            quantity: -0.0,
            limitations: LimitationSet::default(),
        }),
        ReferenceAdmission::new(PERIOD - 1_000_000, 1).unwrap(),
    )
    .unwrap();
    r.accept_fact(
        ReferenceFact::PerpetualTrade(PerpetualTradePriceFact {
            identity: identity(
                s,
                MarketFamily::UsdM,
                SourceRoute::FuturesPublicTrade,
                2,
                PERIOD - 1_500_000,
            ),
            side: TradeSide::Sell,
            price: 101.0,
            quantity: 2.0,
            limitations: LimitationSet::default(),
        }),
        ReferenceAdmission::new(PERIOD - 500_000, 2).unwrap(),
    )
    .unwrap();
    let sample = identity(
        s,
        MarketFamily::UsdM,
        SourceRoute::MarkPrice,
        3,
        PERIOD + 10,
    );
    let envelope = Observation::new(
        ObservationHeader::new(
            DataClass::ProviderAggregateSample,
            ObservationFamily::ReferencePrice,
            sample,
            [],
        ),
        ObservationPayload::ReferencePrice {
            mark_price: 101.0,
            index_price: Some(100.0),
            estimated_settle_price: Some(102.0),
            funding_rate: Some(-0.0),
            next_funding_time_us: Some(CUT + 10 * PERIOD),
        },
    );
    r.accept_batch(
        &ReferenceFactBatch::from_observation(&envelope).unwrap(),
        ReferenceAdmission::new(PERIOD + 11, 3).unwrap(),
    )
    .unwrap();
    r.accept_fact(
        ReferenceFact::FundingPolicy(FundingPolicyAdjustmentSample {
            identity: identity(
                s,
                MarketFamily::UsdM,
                SourceRoute::FundingPolicy,
                4,
                PERIOD + 20,
            ),
            adjusted_rate_cap: 0.01,
            adjusted_rate_floor: -0.01,
            funding_interval_hours: 8,
        }),
        ReferenceAdmission::new(PERIOD + 21, 4).unwrap(),
    )
    .unwrap();
    for (family, route, ordinal, time) in [
        (
            ObservationFamily::FundingPolicy,
            SourceRoute::FundingPolicy,
            5,
            PERIOD + 30,
        ),
        (
            ObservationFamily::ProviderBasis,
            SourceRoute::ProviderBasis,
            6,
            PERIOD + 40,
        ),
    ] {
        r.accept_source_quality(
            ReferenceSourceQuality {
                family,
                identity: identity(s, MarketFamily::UsdM, route, ordinal, time),
                state: SampledSourceState::Healthy,
                reason: SampledSourceReason::None,
                requests: 10,
                provider_weight: 0,
                rate_limits: 0,
                queue_depth: 0,
                queue_high_water: 1,
                dropped_outputs: 0,
                backoff_us: 0,
                limitations: LimitationSet::default(),
            },
            ReferenceAdmission::new(time + 1, ordinal).unwrap(),
        )
        .unwrap();
    }
    for (n, start, time, value) in [
        (7, 0, 400_000_000, 1.0),
        (8, 0, 410_000_000, 2.0),
        (9, PERIOD, 700_000_000, 3.0),
        (10, 2 * PERIOD, 1_000_000_000, 4.0),
    ] {
        r.accept_provider_candidate(
            candidate(s, start, n, time, value),
            ReferenceAdmission::new(time, n).unwrap(),
        )
        .unwrap();
    }
    r
}

pub(super) fn exact(a: ReferenceContinuationState, b: ReferenceContinuationState) {
    assert_eq!(a, b);
    assert_eq!(
        scalar_bits(a),
        scalar_bits(b),
        "numeric PartialEq cannot certify signed-zero bits"
    );
}

fn scalar_bits(s: ReferenceContinuationState) -> Vec<u64> {
    let mut bits = Vec::new();
    let mut push = |value: f64| bits.push(value.to_bits());
    for x in [
        s.spot.map(|v| (v.fact.price, v.fact.quantity)),
        s.perpetual.map(|v| (v.fact.price, v.fact.quantity)),
        s.periods
            .checkpoints
            .latest_spot
            .map(|v| (v.fact.price, v.fact.quantity)),
        s.periods
            .checkpoints
            .latest_perpetual
            .map(|v| (v.fact.price, v.fact.quantity)),
    ]
    .into_iter()
    .flatten()
    {
        push(x.0);
        push(x.1);
    }
    for price in [
        s.mark.map(|v| v.fact.price),
        s.index.map(|v| v.fact.price),
        s.settlement.map(|v| v.fact.price),
        s.funding.and_then(|v| v.fact.funding_rate),
    ]
    .into_iter()
    .flatten()
    {
        push(price);
    }
    if let Some(p) = s.funding_policy {
        push(p.fact.adjusted_rate_cap);
        push(p.fact.adjusted_rate_floor);
    }
    for p in s.periods.retained.into_iter().flatten() {
        for value in [
            Some(p.index_price),
            Some(p.futures_price),
            Some(p.absolute_basis),
            Some(p.basis_rate),
            p.annualized_basis_rate,
        ]
        .into_iter()
        .flatten()
        {
            push(value);
        }
    }
    for cp in s.periods.checkpoints.frozen.into_iter().flatten() {
        if let Some(x) = cp.spot {
            push(x.fact.price);
            push(x.fact.quantity);
        }
        if let Some(x) = cp.perpetual {
            push(x.fact.price);
            push(x.fact.quantity);
        }
        if let Some(v) = cp.basis.metric.value {
            push(v);
        }
    }
    bits
}
