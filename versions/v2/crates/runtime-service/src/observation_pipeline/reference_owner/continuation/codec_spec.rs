use super::super::super::{ReferenceOwner, ReferenceOwnerError};
use super::*;
use v2_market_observation::*;
use v2_runtime_core::{SettingsCandidate, SettingsPort, SharedSettingsSnapshot};

fn settings() -> SharedSettingsSnapshot {
    SettingsPort::new()
        .apply(SettingsCandidate::minimal("BTCUSDT"))
        .unwrap()
}
fn identity(
    s: &SharedSettingsSnapshot,
    route: SourceRoute,
    market: MarketFamily,
    n: u64,
    event: u64,
    receive: u64,
) -> ProviderSampleIdentity {
    ProviderSampleIdentity::new(
        SourceIdentity::new(
            VenueId::Binance,
            market,
            PairIdentity::new("BTCUSDT").unwrap(),
            route,
            IdentityProvenance::PayloadVerified,
            1,
            s.revision(),
            s.fingerprint(),
        ),
        n,
        event,
        receive,
    )
    .unwrap()
}
fn trade(s: &SharedSettingsSnapshot, market: MarketFamily, n: u64, time: u64) -> TypedObservation {
    let route = if market == MarketFamily::Spot {
        SourceRoute::SpotPublicTrade
    } else {
        SourceRoute::FuturesPublicTrade
    };
    Observation::new(
        ObservationHeader::new(
            DataClass::DirectMarketEvent,
            ObservationFamily::ExecutedTrade,
            identity(s, route, market, n, time, time),
            [],
        ),
        ObservationPayload::ExecutedTrade {
            side: TradeSide::Buy,
            price: 101.0,
            total_quantity: -0.0,
        },
    )
}
fn candidate(
    s: &SharedSettingsSnapshot,
    start: u64,
    n: u64,
    receive: u64,
    value: f64,
) -> ProviderBasisCandidate {
    ProviderBasisCandidate {
        identity: identity(
            s,
            SourceRoute::ProviderBasis,
            MarketFamily::UsdM,
            n,
            start,
            receive,
        ),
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
fn capture(r: &ReferenceOwner, s: &SharedSettingsSnapshot, cut: u64) -> ReferenceShellState {
    ReferenceShellState::try_from((r, s, cut)).unwrap()
}
fn roundtrip(r: &ReferenceOwner, s: &SharedSettingsSnapshot, cut: u64) -> ReferenceOwner {
    let value = capture(r, s, cut);
    let mut bytes = [0; ReferenceShellState::MAX_BYTES];
    assert_eq!(bytes.len(), 7027);
    let n = usize::try_from(EncodeRequest {
        state: &value,
        settings: s,
        cut,
        buffer: &mut bytes,
    })
    .unwrap();
    let (decoded, allocations) =
        crate::observation_pipeline_spec::count_local_handoff_allocations(|| {
            ReferenceShellState::try_from(DecodeRequest {
                bytes: &bytes[..n],
                settings: s,
                cut,
            })
        });
    let decoded = decoded.unwrap();
    assert_eq!(allocations, 0);
    assert!(std::sync::Arc::ptr_eq(&decoded.settings, s));
    let mut again = [0; ReferenceShellState::MAX_BYTES];
    let m = usize::try_from(EncodeRequest {
        state: &decoded,
        settings: s,
        cut,
        buffer: &mut again,
    })
    .unwrap();
    assert_eq!(&bytes[..n], &again[..m]);
    assert_eq!(decoded, value);
    ReferenceOwner::try_from((decoded, s, cut)).unwrap()
}

#[test]
fn independent_empty_reference_fixture_pins_all_nested_fields() {
    let s = settings();
    let r = ReferenceOwner::new(&s).unwrap();
    let value = capture(&r, &s, 0);
    let mut bytes = [0; ReferenceShellState::MAX_BYTES];
    let n = usize::try_from(EncodeRequest {
        state: &value,
        settings: &s,
        cut: 0,
        buffer: &mut bytes,
    })
    .unwrap();
    let mut expected = 1u32.to_le_bytes().to_vec();
    expected.extend(s.schema_version().to_le_bytes());
    expected.extend(s.revision().to_le_bytes());
    expected.extend(s.fingerprint().to_le_bytes());
    expected.extend(1u32.to_le_bytes());
    expected.extend(s.revision().to_le_bytes());
    expected.extend(s.fingerprint().to_le_bytes());
    expected.push(7);
    expected.extend(b"BTCUSDT");
    for _ in 0..2 {
        expected.extend(s.candidate().stale_after_us.to_le_bytes());
        expected.extend(s.candidate().max_cross_source_skew_us.to_le_bytes());
    }
    expected.extend([0; 4]);
    expected.extend(s.candidate().stale_after_us.to_le_bytes());
    expected.extend(s.candidate().max_cross_source_skew_us.to_le_bytes());
    expected.extend([0; 16]);
    expected.extend(s.candidate().stale_after_us.to_le_bytes());
    expected.extend(s.candidate().max_cross_source_skew_us.to_le_bytes());
    expected.extend(1u64.to_le_bytes());
    expected.push(0);
    assert_eq!(n, 145);
    assert_eq!(&bytes[..n], expected);
    roundtrip(&r, &s, 0);
}
#[test]
fn full_periods_frozen_pending_future_values_and_quality_roundtrip_with_next_transition() {
    let s = settings();
    let mut r = ReferenceOwner::new(&s).unwrap();
    let p = 300_000_000;
    for k in 0..3 {
        let end = (k + 1) * p;
        r.apply(
            trade(&s, MarketFamily::Spot, 10 + k * 2, end - 10),
            end - 10,
        )
        .unwrap();
        r.apply(trade(&s, MarketFamily::UsdM, 11 + k * 2, end - 9), end - 9)
            .unwrap();
        r.on_timer(end).unwrap();
        r.apply_provider_candidate(
            candidate(&s, k * p, 30 + k, end + 1, k as f64 + 1.0),
            end + 1,
        )
        .unwrap();
    }
    r.apply_provider_candidate(candidate(&s, 3 * p, 40, 3 * p + 2, 4.0), 3 * p + 2)
        .unwrap();
    for (time, route, family, payload) in [
        (
            3 * p + 3,
            SourceRoute::MarkPrice,
            ObservationFamily::ReferencePrice,
            ObservationPayload::ReferencePrice {
                mark_price: 100.0,
                index_price: Some(100.0),
                estimated_settle_price: Some(100.0),
                funding_rate: Some(-0.0),
                next_funding_time_us: Some(8 * p),
            },
        ),
        (
            3 * p + 4,
            SourceRoute::FundingPolicy,
            ObservationFamily::FundingPolicy,
            ObservationPayload::FundingPolicy {
                adjusted_rate_cap: 0.001,
                adjusted_rate_floor: -0.001,
                funding_interval_hours: 8,
            },
        ),
    ] {
        let obs = Observation::new(
            ObservationHeader::new(
                DataClass::ProviderAggregateSample,
                family,
                identity(&s, route, MarketFamily::UsdM, 50, time, time),
                [],
            ),
            payload,
        );
        r.apply(obs, time).unwrap();
    }
    for (i, family, route) in [
        (
            5,
            ObservationFamily::FundingPolicy,
            SourceRoute::FundingPolicy,
        ),
        (
            6,
            ObservationFamily::ProviderBasis,
            SourceRoute::ProviderBasis,
        ),
    ] {
        let time = 3 * p + i;
        let q = ReferenceSourceQuality {
            family,
            identity: identity(&s, route, MarketFamily::UsdM, 60 + i, time, time),
            state: SampledSourceState::Healthy,
            reason: SampledSourceReason::None,
            requests: 1,
            provider_weight: 0,
            rate_limits: 0,
            queue_depth: 0,
            queue_high_water: 0,
            dropped_outputs: 0,
            backoff_us: 0,
            limitations: LimitationSet::default(),
        };
        r.apply(
            Observation::new(
                ObservationHeader::new(DataClass::QualityMetadata, family, q.identity, []),
                ObservationPayload::ReferenceSourceQuality(q),
            ),
            time,
        )
        .unwrap();
    }
    let cut = 3 * p + 50;
    let state = capture(&r, &s, cut);
    assert_eq!(state.domain.periods.retained.iter().flatten().count(), 3);
    assert_eq!(
        state
            .domain
            .periods
            .checkpoints
            .frozen
            .iter()
            .flatten()
            .count(),
        3
    );
    assert!(state.domain.periods.checkpoints.next_boundary_us.is_some());
    assert!(
        state
            .latest
            .unwrap()
            .periods
            .latest_reconciliation
            .unwrap()
            .metric
            .observed_at_us
            > cut
    );
    let mut restored = roundtrip(&r, &s, cut);
    assert_eq!(
        r.apply_provider_candidate(candidate(&s, 3 * p, 80, 3 * p + 7, 4.0), 3 * p + 7),
        restored.apply_provider_candidate(candidate(&s, 3 * p, 80, 3 * p + 7, 4.0), 3 * p + 7)
    );
    assert_eq!(r.on_timer(4 * p), restored.on_timer(4 * p));
    assert_eq!(capture(&r, &s, 5 * p), capture(&restored, &s, 5 * p));
}
#[test]
fn max_ordinal_old_or_absent_cache_is_preserved_without_new_eligibility_rules() {
    for populated in [false, true] {
        let s = settings();
        let mut r = ReferenceOwner::new(&s).unwrap();
        if populated {
            r.apply(trade(&s, MarketFamily::Spot, 1, 10), 10).unwrap();
        }
        r.next_admission_ordinal = u64::MAX;
        assert_eq!(
            r.apply(trade(&s, MarketFamily::UsdM, 2, 11), 11),
            Err(ReferenceOwnerError::AdmissionOverflow)
        );
        let mut restored = roundtrip(&r, &s, 100);
        assert_eq!(
            r.apply(trade(&s, MarketFamily::Spot, 3, 12), 12),
            restored.apply(trade(&s, MarketFamily::Spot, 3, 12), 12)
        );
        assert_eq!(capture(&r, &s, 100), capture(&restored, &s, 100));
    }
}

#[test]
fn retained_max_revision_confirmation_and_invalid_cached_state_are_not_recomputed() {
    let s = settings();
    let mut r = ReferenceOwner::new(&s).unwrap();
    r.apply_provider_candidate(candidate(&s, 0, 1, 100, 1.0), 100)
        .unwrap();
    let mut value = capture(&r, &s, 200);
    for p in value.domain.periods.retained.iter_mut().flatten() {
        p.provider_period_revision = Some(u64::MAX);
    }
    value
        .latest
        .as_mut()
        .unwrap()
        .periods
        .latest
        .as_mut()
        .unwrap()
        .provider_period_revision = Some(u64::MAX);
    r = ReferenceOwner::try_from((value, &s, 200)).unwrap();
    let mut restored = roundtrip(&r, &s, 200);
    for (n, value) in [(2, 1.0), (3, 2.0)] {
        let fact = candidate(&s, 0, n, 100 + n, value);
        assert_eq!(
            r.apply_provider_candidate(fact, 100 + n),
            restored.apply_provider_candidate(fact, 100 + n)
        );
        assert_eq!(capture(&r, &s, 200), capture(&restored, &s, 200));
    }
    let mut bad = capture(&r, &s, 200);
    bad.latest
        .as_mut()
        .unwrap()
        .periods
        .latest_reconciliation
        .as_mut()
        .unwrap()
        .metric
        .value = Some(f64::INFINITY);
    let mut bytes = [0; ReferenceShellState::MAX_BYTES];
    let n = put(EncodeRequest {
        state: &bad,
        settings: &s,
        cut: 200,
        buffer: &mut bytes,
    })
    .unwrap();
    assert!(
        ReferenceShellState::try_from(DecodeRequest {
            bytes: &bytes[..n],
            settings: &s,
            cut: 200
        })
        .is_err()
    );
    let good = capture(&r, &s, 200);
    let n = usize::try_from(EncodeRequest {
        state: &good,
        settings: &s,
        cut: 200,
        buffer: &mut bytes,
    })
    .unwrap();
    for length in [0, 23, 24, n - 1] {
        assert!(
            ReferenceShellState::try_from(DecodeRequest {
                bytes: &bytes[..length],
                settings: &s,
                cut: 200
            })
            .is_err()
        );
    }
    bytes[n] = 0;
    assert!(
        ReferenceShellState::try_from(DecodeRequest {
            bytes: &bytes[..n + 1],
            settings: &s,
            cut: 200
        })
        .is_err()
    );
}
