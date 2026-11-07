use super::{fixture::*, *};
use crate::*;

#[test]
fn forged_reference_state_is_rejected_without_mutating_the_original_owner() {
    let s = settings();
    let live = full(&s);
    let original = live.export_continuation(&s, CUT).unwrap();
    type Mutation = fn(&mut ReferenceContinuationState);
    let mutations: &[Mutation] = &[
        |v| v.schema_version += 1,
        |v| v.settings_fingerprint ^= 1,
        |v| v.pair = PairIdentity::new("ETHUSDT").unwrap(),
        |v| v.divergence_policy.stale_after_us = 0,
        |v| v.periods.policy.stale_after_us += 1,
        |v| v.periods.checkpoints.policy.max_cross_source_skew_us += 1,
        |v| v.mark.as_mut().unwrap().fact.price = f64::NAN,
        |v| v.spot.as_mut().unwrap().fact.quantity = -1.0,
        |v| v.mark.as_mut().unwrap().admission.admission_ordinal = 0,
        |v| v.last_admission = None,
        |v| v.periods.last_admission = None,
        |v| v.periods.retained.swap(0, 1),
        |v| {
            v.periods.retained[2]
                .as_mut()
                .unwrap()
                .provider_period_revision = None
        },
        |v| {
            v.periods.retained[2]
                .as_mut()
                .unwrap()
                .provider_period_revision = Some(0)
        },
        |v| {
            v.periods.retained[2].as_mut().unwrap().record_kind =
                ProviderBasisRecordKind::OutsideRetentionAudit
        },
        |v| {
            v.periods.retained[2]
                .as_mut()
                .unwrap()
                .closed_at_confirmation = false
        },
        |v| v.periods.retained[0].as_mut().unwrap().index_price = 0.0,
        |v| {
            v.periods.checkpoints.frozen[0]
                .as_mut()
                .unwrap()
                .basis
                .metric
                .value = Some(7.0)
        },
        |v| v.periods.checkpoints.next_boundary_us = None,
        |v| *v.periods.checkpoints.next_boundary_us.as_mut().unwrap() += 1,
        |v| {
            v.periods
                .checkpoints
                .latest_spot
                .as_mut()
                .unwrap()
                .fact
                .quantity = 4.0
        },
        |v| v.spot.as_mut().unwrap().fact.identity.source.route = SourceRoute::MarkPrice,
        |v| {
            v.funding_policy_quality.as_mut().unwrap().fact.family =
                ObservationFamily::ProviderBasis
        },
        |v| v.index.as_mut().unwrap().admission.admission_time_us = 700_000_000,
        |v| {
            v.funding_policy
                .as_mut()
                .unwrap()
                .fact
                .funding_interval_hours = 0
        },
        |v| v.funding_policy.as_mut().unwrap().fact.adjusted_rate_floor = 1.0,
        |v| v.perpetual.as_mut().unwrap().fact.limitations = LimitationSet::from_bits(1 << 63),
    ];
    for (index, mutate) in mutations.iter().enumerate() {
        let mut forged = original;
        mutate(&mut forged);
        assert!(
            ReferenceObservationReducer::restore_continuation(forged, &s, CUT).is_err(),
            "forgery {index} accepted"
        );
        exact(live.export_continuation(&s, CUT).unwrap(), original);
    }
}

#[test]
fn period_admission_bounds_inputs_even_when_root_bounds_everything() {
    let s = settings();
    let live = full(&s);
    let mut state = live.export_continuation(&s, CUT).unwrap();
    state.last_admission = Some(ReferenceAdmission::new(1_000_000_000, 20).unwrap());
    state.periods.last_admission = state.periods.retained[1].map(|p| p.admission);
    assert!(ReferenceObservationReducer::restore_continuation(state, &s, CUT).is_err());
}

#[test]
fn lower_retained_ordinal_cannot_have_later_admission_time() {
    let s = settings();
    let sample = full(&s).snapshot(CUT);
    let mut live = reducer(&s);
    let mut mark = sample.mark.unwrap().fact;
    mark.identity = identity(&s, MarketFamily::UsdM, SourceRoute::MarkPrice, 1, 0);
    live.accept_fact(
        ReferenceFact::Mark(mark),
        ReferenceAdmission::new(1000, 1).unwrap(),
    )
    .unwrap();
    let mut index = sample.index.unwrap().fact;
    index.identity = identity(&s, MarketFamily::UsdM, SourceRoute::MarkPrice, 2, 1000);
    live.accept_fact(
        ReferenceFact::Index(index),
        ReferenceAdmission::new(2000, 5).unwrap(),
    )
    .unwrap();
    let mut policy = sample.funding_policy.unwrap().fact;
    policy.identity = identity(&s, MarketFamily::UsdM, SourceRoute::FundingPolicy, 3, 2000);
    live.accept_fact(
        ReferenceFact::FundingPolicy(policy),
        ReferenceAdmission::new(3000, 10).unwrap(),
    )
    .unwrap();
    let mut state = live.export_continuation(&s, CUT).unwrap();
    state.mark.as_mut().unwrap().admission.admission_time_us = 2500;
    assert!(ReferenceObservationReducer::restore_continuation(state, &s, CUT).is_err());
}

#[test]
fn one_coadmitted_reference_envelope_cannot_have_different_source_identities() {
    let s = settings();
    let mut state = full(&s).export_continuation(&s, CUT).unwrap();
    state
        .index
        .as_mut()
        .unwrap()
        .fact
        .identity
        .provider_sequence += 100;
    assert!(ReferenceObservationReducer::restore_continuation(state, &s, CUT).is_err());
}

#[test]
fn one_admission_cannot_describe_two_different_provider_periods() {
    let s = settings();
    let mut state = full(&s).export_continuation(&s, CUT).unwrap();
    let prior = state.periods.retained[0].unwrap().admission;
    let next = state.periods.retained[1].as_mut().unwrap();
    next.admission = prior;
    next.identity.receive_time_us = prior.admission_time_us;
    next.closed_at_confirmation = false;
    next.limitations = LimitationSet::from_codes([LimitationCode::ProvisionalProviderPeriod]);
    assert!(ReferenceObservationReducer::restore_continuation(state, &s, CUT).is_err());
}

#[test]
fn repeated_frozen_trade_admission_cannot_change_quantity_sign_bits() {
    let s = settings();
    let mut state = full(&s).export_continuation(&s, CUT).unwrap();
    assert_eq!(
        state.spot.unwrap().fact.quantity.to_bits(),
        (-0.0f64).to_bits()
    );
    state.periods.checkpoints.frozen[0]
        .as_mut()
        .unwrap()
        .spot
        .as_mut()
        .unwrap()
        .fact
        .quantity = 0.0;
    assert!(ReferenceObservationReducer::restore_continuation(state, &s, CUT).is_err());
}

#[test]
fn absent_seed_cannot_own_a_pending_clock_or_checkpoint() {
    let s = settings();
    let mut state = reducer(&s).export_continuation(&s, CUT).unwrap();
    state.periods.checkpoints.next_boundary_us = Some(0);
    assert!(ReferenceObservationReducer::restore_continuation(state, &s, CUT).is_err());
    let mut state = reducer(&s).export_continuation(&s, CUT).unwrap();
    state.periods.checkpoints.frozen[0] = full(&s)
        .export_continuation(&s, CUT)
        .unwrap()
        .periods
        .checkpoints
        .frozen[0];
    assert!(ReferenceObservationReducer::restore_continuation(state, &s, CUT).is_err());
}

#[test]
fn frozen_inputs_cannot_reverse_local_admission_order_even_across_absence() {
    let s = settings();
    for spot_side in [true, false] {
        let mut live = reducer(&s);
        for n in [1, 2] {
            let source = identity(
                &s,
                if spot_side {
                    MarketFamily::Spot
                } else {
                    MarketFamily::UsdM
                },
                if spot_side {
                    SourceRoute::SpotPublicTrade
                } else {
                    SourceRoute::FuturesPublicTrade
                },
                n,
                n * 10,
            );
            let fact = if spot_side {
                ReferenceFact::SpotTrade(SpotTradePriceFact {
                    identity: source,
                    side: TradeSide::Buy,
                    price: 100.0 + n as f64,
                    quantity: 1.0,
                    limitations: LimitationSet::default(),
                })
            } else {
                ReferenceFact::PerpetualTrade(PerpetualTradePriceFact {
                    identity: source,
                    side: TradeSide::Buy,
                    price: 100.0 + n as f64,
                    quantity: 1.0,
                    limitations: LimitationSet::default(),
                })
            };
            live.accept_fact(fact, ReferenceAdmission::new(n * 10 + 1, n).unwrap())
                .unwrap();
            live.on_timer(n * PERIOD).unwrap();
        }
        live.on_timer(3 * PERIOD).unwrap();
        let original = live.export_continuation(&s, CUT).unwrap();
        exact(
            original,
            ReferenceObservationReducer::restore_continuation(original, &s, CUT)
                .unwrap()
                .export_continuation(&s, CUT)
                .unwrap(),
        );
        for gap in [false, true] {
            let mut forged = original;
            let cp = &mut forged.periods.checkpoints;
            if spot_side {
                let a = cp.frozen[0].unwrap().spot;
                cp.frozen[0].as_mut().unwrap().spot = cp.frozen[2].unwrap().spot;
                cp.frozen[2].as_mut().unwrap().spot = a;
                if gap {
                    cp.frozen[1].as_mut().unwrap().spot = None;
                }
            } else {
                let a = cp.frozen[0].unwrap().perpetual;
                cp.frozen[0].as_mut().unwrap().perpetual = cp.frozen[2].unwrap().perpetual;
                cp.frozen[2].as_mut().unwrap().perpetual = a;
                if gap {
                    cp.frozen[1].as_mut().unwrap().perpetual = None;
                }
            }
            for frozen in cp.frozen.iter_mut().flatten() {
                frozen.basis = SpotPerpetualBasisReducer::new(original.divergence_policy).assess(
                    frozen.spot.as_ref().map(|v| &v.fact),
                    frozen.perpetual.as_ref().map(|v| &v.fact),
                    frozen.period_end_us,
                );
            }
            assert!(
                ReferenceObservationReducer::restore_continuation(forged, &s, CUT).is_err(),
                "reversed inputs accepted: spot={spot_side}, gap={gap}"
            );
            exact(original, live.export_continuation(&s, CUT).unwrap());
        }
    }
}

#[test]
fn mark_only_and_quality_only_root_state_leave_period_owner_empty() {
    let s = settings();
    let mut live = reducer(&s);
    live.accept_fact(
        ReferenceFact::Mark(MarkPriceFact {
            identity: identity(&s, MarketFamily::UsdM, SourceRoute::MarkPrice, 0, 0),
            price: 100.0,
        }),
        ReferenceAdmission::new(1, 1).unwrap(),
    )
    .unwrap();
    let state = live.export_continuation(&s, CUT).unwrap();
    assert!(!state.is_genuinely_empty());
    assert_eq!(state.periods.last_admission, None);
    assert_eq!(state.periods.checkpoints.next_boundary_us, None);
    let restored = ReferenceObservationReducer::restore_continuation(state, &s, CUT).unwrap();
    exact(state, restored.export_continuation(&s, CUT).unwrap());
    let mut quality_only = reducer(&s);
    quality_only
        .accept_source_quality(
            full(&s).snapshot(CUT).provider_basis_quality.unwrap().fact,
            ReferenceAdmission::new(PERIOD + 41, 1).unwrap(),
        )
        .unwrap();
    let state = quality_only.export_continuation(&s, CUT).unwrap();
    assert!(!state.is_genuinely_empty());
    assert_eq!(state.periods.last_admission, None);
    exact(
        state,
        ReferenceObservationReducer::restore_continuation(state, &s, CUT)
            .unwrap()
            .export_continuation(&s, CUT)
            .unwrap(),
    );
}

#[test]
fn future_provider_end_and_pending_clock_are_not_future_observations() {
    let s = settings();
    let mut live = reducer(&s);
    live.accept_provider_candidate(
        candidate(&s, 0, 0, 1, 1.0),
        ReferenceAdmission::new(1, 1).unwrap(),
    )
    .unwrap();
    let state = live.export_continuation(&s, 10).unwrap();
    assert!(state.periods.checkpoints.next_boundary_us.unwrap() > 10);
    assert!(!state.periods.retained[2].unwrap().closed_at_confirmation);
    exact(
        state,
        ReferenceObservationReducer::restore_continuation(state, &s, 10)
            .unwrap()
            .export_continuation(&s, 10)
            .unwrap(),
    );
}

#[test]
fn simulated_exhausted_revision_and_ordinal_are_not_wrapped_or_reset() {
    let s = settings();
    let mut state = full(&s).export_continuation(&s, CUT).unwrap();
    state.periods.retained[2]
        .as_mut()
        .unwrap()
        .provider_period_revision = Some(u64::MAX);
    state.last_admission = Some(ReferenceAdmission::new(CUT - 1, u64::MAX).unwrap());
    let mut restored = ReferenceObservationReducer::restore_continuation(state, &s, CUT).unwrap();
    exact(state, restored.export_continuation(&s, CUT).unwrap());
    assert!(
        restored
            .accept_provider_candidate(
                candidate(&s, 2 * PERIOD, 20, CUT, 5.0),
                ReferenceAdmission::new(CUT, u64::MAX).unwrap()
            )
            .is_err()
    );
    exact(state, restored.export_continuation(&s, CUT).unwrap());
}

#[test]
fn exhausted_period_revision_rejects_change_but_allows_same_tuple_confirmation() {
    let s = settings();
    let mut state = full(&s).export_continuation(&s, CUT).unwrap();
    state.periods.retained[2]
        .as_mut()
        .unwrap()
        .provider_period_revision = Some(u64::MAX);
    let mut restored = ReferenceObservationReducer::restore_continuation(state, &s, CUT).unwrap();
    assert_eq!(
        restored.accept_provider_candidate(
            candidate(&s, 2 * PERIOD, 20, 1_100_000_000, 5.0),
            ReferenceAdmission::new(1_100_000_000, 11).unwrap()
        ),
        Err(ReferenceStateError::Period(
            ProviderBasisPeriodError::ArithmeticOverflow
        ))
    );
    exact(state, restored.export_continuation(&s, CUT).unwrap());
    let sample = restored
        .accept_provider_candidate(
            candidate(&s, 2 * PERIOD, 20, 1_100_000_000, 4.0),
            ReferenceAdmission::new(1_100_000_000, 11).unwrap(),
        )
        .unwrap();
    assert_eq!(sample.provider_period_revision, Some(u64::MAX));
    assert_eq!(
        sample.record_kind,
        ProviderBasisRecordKind::SameValueConfirmation
    );
    let confirmed = restored.export_continuation(&s, CUT).unwrap();
    exact(
        confirmed,
        ReferenceObservationReducer::restore_continuation(confirmed, &s, CUT)
            .unwrap()
            .export_continuation(&s, CUT)
            .unwrap(),
    );
}

#[test]
fn surviving_reference_bundle_subset_does_not_require_original_mark() {
    let s = settings();
    let mut live = full(&s);
    let before = live.export_continuation(&s, CUT).unwrap();
    live.accept_fact(
        ReferenceFact::Mark(MarkPriceFact {
            identity: identity(
                &s,
                MarketFamily::UsdM,
                SourceRoute::MarkPrice,
                20,
                1_100_000_000,
            ),
            price: 102.0,
        }),
        ReferenceAdmission::new(1_100_000_001, 11).unwrap(),
    )
    .unwrap();
    let state = live.export_continuation(&s, CUT).unwrap();
    assert_ne!(
        state.mark.unwrap().admission,
        before.mark.unwrap().admission
    );
    assert_eq!(state.index, before.index);
    assert_eq!(state.settlement, before.settlement);
    assert_eq!(state.funding, before.funding);
    exact(
        state,
        ReferenceObservationReducer::restore_continuation(state, &s, CUT)
            .unwrap()
            .export_continuation(&s, CUT)
            .unwrap(),
    );
}

#[test]
fn corrupt_measurement_export_fails_without_repairing_existing_admission() {
    let s = settings();
    let mut live = reducer(&s);
    // The old store path is intentionally unchanged. New continuation boundary
    // rejects corrupt held measurement rather than normalizing it to zero.
    let nan = f64::from_bits(0x7ff8_0000_0000_0042);
    live.accept_fact(
        ReferenceFact::Mark(MarkPriceFact {
            identity: identity(&s, MarketFamily::UsdM, SourceRoute::MarkPrice, 0, 0),
            price: nan,
        }),
        ReferenceAdmission::new(1, 1).unwrap(),
    )
    .unwrap();
    let before = live.snapshot(CUT).mark.unwrap();
    assert!(live.export_continuation(&s, CUT).is_err());
    let after = live.snapshot(CUT).mark.unwrap();
    assert_eq!(before.admission, after.admission);
    assert_eq!(before.fact.price.to_bits(), after.fact.price.to_bits());
}

#[test]
fn scope_cut_measurements_and_genuine_empty_are_distinct() {
    let s = settings();
    let empty = reducer(&s).export_continuation(&s, 0).unwrap();
    assert!(empty.is_genuinely_empty());
    let live = full(&s);
    let state = live.export_continuation(&s, CUT).unwrap();
    assert!(!state.is_genuinely_empty());
    assert!(live.export_continuation(&s, 500_000_000).is_err());
    let mut candidate = s.candidate().clone();
    candidate.leverage += 1.0;
    let other = v2_runtime_core::SettingsPort::new()
        .apply(candidate)
        .unwrap();
    assert!(ReferenceObservationReducer::restore_continuation(empty, &other, CUT).is_err());
    assert!(!std::mem::needs_drop::<ReferenceContinuationState>());
    assert!(std::mem::size_of::<ReferenceContinuationState>() <= 8192);
    fn copy_type<T: Copy>() {}
    copy_type::<ReferenceContinuationState>();
    assert!(std::sync::Arc::ptr_eq(&s, &s.clone()));
}
