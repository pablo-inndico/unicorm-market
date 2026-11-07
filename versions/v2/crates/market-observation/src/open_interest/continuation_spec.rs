use super::*;
use crate::*;
use v2_runtime_core::{SettingsCandidate, SettingsPort};

fn settings() -> SharedSettingsSnapshot {
    SettingsPort::new()
        .apply(SettingsCandidate::minimal("BTCUSDT"))
        .unwrap()
}

fn reducer(settings: &SharedSettingsSnapshot) -> OpenInterestReducer {
    let c = settings.candidate();
    OpenInterestReducer::new(OpenInterestPolicy {
        freshness_us: c.open_interest_freshness_us,
        max_join_skew_us: c.max_cross_source_skew_us,
        metric_window_us: c.open_interest_poll_us,
    })
    .unwrap()
}

fn input(
    settings: &SharedSettingsSnapshot,
    route: SourceRoute,
    sequence: u64,
    time: u64,
    value: f64,
) -> TypedObservation {
    let source = SourceIdentity::new(
        VenueId::Binance,
        MarketFamily::UsdM,
        PairIdentity::new("BTCUSDT").unwrap(),
        route,
        IdentityProvenance::CompatibilityRoute,
        1,
        settings.revision(),
        settings.fingerprint(),
    );
    let (family, payload) = if route == SourceRoute::MarkPrice {
        (
            ObservationFamily::ReferencePrice,
            ObservationPayload::ReferencePrice {
                mark_price: value,
                index_price: None,
                funding_rate: None,
                estimated_settle_price: None,
                next_funding_time_us: None,
            },
        )
    } else {
        (
            ObservationFamily::CurrentOpenInterest,
            ObservationPayload::CurrentOpenInterest {
                open_interest_base: value,
                requested_cadence_us: 1_000_000,
                observed_cadence_us: None,
                rate_limited: false,
            },
        )
    };
    Observation::new(
        ObservationHeader::new(
            DataClass::ProviderAggregateSample,
            family,
            ProviderSampleIdentity::new(source, sequence, time, time + 5).unwrap(),
            [],
        ),
        payload,
    )
}

#[test]
fn actual_mark_only_state_preserves_next_oi_marked_value_after_restore() {
    let settings = settings();
    let mut uninterrupted = reducer(&settings);
    assert_eq!(
        uninterrupted.apply(
            input(&settings, SourceRoute::MarkPrice, 1, 1000, 100.0),
            1005
        ),
        OpenInterestApplyOutcome::Applied
    );
    let state = uninterrupted.export_continuation(&settings, 1200).unwrap();
    let mut resumed = OpenInterestReducer::restore_continuation(state, &settings, 1200).unwrap();
    let oi = input(&settings, SourceRoute::CurrentOpenInterest, 1, 1500, 2.5);
    assert_eq!(uninterrupted.apply(oi, 1505), resumed.apply(oi, 1505));
    assert_eq!(
        uninterrupted.snapshot().marked_quote_amount.value,
        Some(250.0)
    );
    assert_eq!(
        resumed.snapshot(),
        uninterrupted.snapshot(),
        "actual selected mark must survive restore before the first OI"
    );
}

const CUT: u64 = 1_000_000_000;

#[test]
fn validator_rejects_impossible_cached_marked_branches() {
    let settings = settings();
    let original = ready(&settings)
        .export_continuation(&settings, CUT)
        .unwrap();
    let mut stale_authority = original;
    stale_authority.snapshot.marked_quote_amount.observed_at_us = CUT;
    let mut overflow = original;
    overflow.snapshot.marked_quote_amount.value = None;
    overflow.snapshot.marked_quote_amount.availability = ObservationAvailability::Unavailable;
    overflow.snapshot.marked_quote_amount.limitations =
        LimitationSet::from_codes([LimitationCode::ArithmeticOverflow]);
    let mut overflow_without_mark = overflow;
    overflow_without_mark.selected_mark = None;
    let mut overflow_without_inputs = overflow;
    overflow_without_inputs.snapshot.marked_inputs = None;
    let mut skewed = reducer(&settings);
    skewed.apply(
        input(&settings, SourceRoute::MarkPrice, 1, 1000, 100.0),
        1005,
    );
    skewed.apply(
        input(
            &settings,
            SourceRoute::CurrentOpenInterest,
            1,
            2_000_000,
            2.0,
        ),
        2_000_005,
    );
    let mut skew_authority = skewed.export_continuation(&settings, CUT).unwrap();
    skew_authority.snapshot.marked_quote_amount.value = Some(200.0);
    skew_authority.snapshot.marked_quote_amount.availability =
        ObservationAvailability::Authoritative;
    skew_authority.snapshot.marked_quote_amount.limitations = LimitationSet::default();
    skew_authority.snapshot.marked_inputs = Some(OpenInterestMetricInputs {
        current: skew_authority.current.unwrap().identity,
        previous: None,
        mark: Some(skew_authority.selected_mark.unwrap().0),
    });
    for state in [
        stale_authority,
        overflow,
        overflow_without_mark,
        overflow_without_inputs,
        skew_authority,
    ] {
        assert!(
            OpenInterestReducer::restore_continuation(state, &settings, CUT).is_err(),
            "impossible marked branch accepted: {state:?}"
        );
    }
}

#[test]
fn validator_rejects_impossible_relative_availability_limitation_shapes() {
    let settings = settings();
    let original = ready(&settings)
        .export_continuation(&settings, CUT)
        .unwrap();
    let mut stale_without_reason = original;
    stale_without_reason.snapshot.relative_change.availability = ObservationAvailability::Stale;
    let mut wrong_authoritative = original;
    wrong_authoritative
        .snapshot
        .relative_change
        .limitations
        .insert(LimitationCode::ZeroDenominator);
    let mut both_errors = original;
    both_errors.snapshot.relative_change.value = None;
    both_errors.snapshot.relative_change.availability = ObservationAvailability::Unavailable;
    both_errors.snapshot.relative_change.limitations = LimitationSet::from_codes([
        LimitationCode::ZeroDenominator,
        LimitationCode::ArithmeticOverflow,
    ]);
    let mut first = reducer(&settings);
    first.apply(
        input(&settings, SourceRoute::CurrentOpenInterest, 1, 1000, 1.0),
        1005,
    );
    let mut wrong_warming = first.export_continuation(&settings, CUT).unwrap();
    wrong_warming
        .snapshot
        .relative_change
        .limitations
        .insert(LimitationCode::ZeroDenominator);
    first.refresh(CUT);
    let mut stale_without_predecessor = first.export_continuation(&settings, CUT).unwrap();
    stale_without_predecessor
        .snapshot
        .relative_change
        .limitations
        .insert(LimitationCode::ArithmeticOverflow);
    for state in [
        stale_without_reason,
        wrong_authoritative,
        both_errors,
        wrong_warming,
        stale_without_predecessor,
    ] {
        assert!(
            OpenInterestReducer::restore_continuation(state, &settings, CUT).is_err(),
            "impossible relative shape accepted: {state:?}"
        );
    }
}

fn exact(left: OpenInterestContinuationState, right: OpenInterestContinuationState) {
    assert_eq!(left, right);
    assert_eq!(
        left.current.map(|v| v.open_interest_base.to_bits()),
        right.current.map(|v| v.open_interest_base.to_bits())
    );
    assert_eq!(
        left.selected_mark.map(|v| v.1.to_bits()),
        right.selected_mark.map(|v| v.1.to_bits())
    );
    assert_eq!(
        left.snapshot
            .current
            .map(|v| v.open_interest_base.to_bits()),
        right
            .snapshot
            .current
            .map(|v| v.open_interest_base.to_bits())
    );
    assert_eq!(
        left.snapshot.relative_change.value.map(f64::to_bits),
        right.snapshot.relative_change.value.map(f64::to_bits)
    );
    assert_eq!(
        left.snapshot.marked_quote_amount.value.map(f64::to_bits),
        right.snapshot.marked_quote_amount.value.map(f64::to_bits)
    );
}

fn split_and_continue(mut live: OpenInterestReducer, settings: &SharedSettingsSnapshot) {
    let initial = live.export_continuation(settings, CUT).unwrap();
    let mut restored = OpenInterestReducer::restore_continuation(initial, settings, CUT).unwrap();
    exact(
        initial,
        restored.export_continuation(settings, CUT).unwrap(),
    );
    let mut changed_mark = input(settings, SourceRoute::MarkPrice, 0, 500, 200.0);
    changed_mark.header.sample.source.source_generation = 3;
    changed_mark.header.sample.source.provenance = IdentityProvenance::PayloadVerified;
    let mut reset = input(settings, SourceRoute::CurrentOpenInterest, 1, 15_000, 4.0);
    reset.header.sample.source.source_generation = 4;
    for event in [
        input(settings, SourceRoute::CurrentOpenInterest, 5, 10_000, 3.0),
        changed_mark,
        reset,
        reset,
        input(settings, SourceRoute::CurrentOpenInterest, 6, 16_000, 5.0),
    ] {
        let time = event.header.sample.receive_time_us;
        assert_eq!(live.apply(event, time), restored.apply(event, time));
        exact(
            live.export_continuation(settings, CUT).unwrap(),
            restored.export_continuation(settings, CUT).unwrap(),
        );
    }
    for time in [CUT, 1, CUT] {
        live.refresh(time);
        restored.refresh(time);
        exact(
            live.export_continuation(settings, CUT).unwrap(),
            restored.export_continuation(settings, CUT).unwrap(),
        );
    }
}

#[test]
fn actual_empty_current_only_and_mark_only_states_roundtrip_and_continue() {
    let settings = settings();
    let empty = reducer(&settings);
    assert!(
        empty
            .export_continuation(&settings, 0)
            .unwrap()
            .is_genuinely_empty()
    );
    split_and_continue(empty, &settings);
    for route in [SourceRoute::MarkPrice, SourceRoute::CurrentOpenInterest] {
        let mut live = reducer(&settings);
        live.apply(input(&settings, route, 0, 0, 2.0), 5);
        assert!(
            !live
                .export_continuation(&settings, CUT)
                .unwrap()
                .is_genuinely_empty()
        );
        split_and_continue(live, &settings);
    }
}

#[test]
fn actual_stale_relative_none_and_value_states_preserve_limitations_and_bits() {
    let settings = settings();
    for (previous, next) in [
        (1.0, None),
        (0.0, Some(1.0)),
        (f64::MIN_POSITIVE, Some(f64::MAX)),
        (1.0, Some(2.0)),
    ] {
        let mut live = reducer(&settings);
        live.apply(
            input(
                &settings,
                SourceRoute::CurrentOpenInterest,
                1,
                1000,
                previous,
            ),
            1005,
        );
        if let Some(value) = next {
            live.apply(
                input(&settings, SourceRoute::CurrentOpenInterest, 2, 2000, value),
                2005,
            );
        }
        live.refresh(CUT);
        assert_eq!(
            live.snapshot().relative_change.availability,
            ObservationAvailability::Stale
        );
        assert!(
            live.snapshot()
                .relative_change
                .limitations
                .contains(LimitationCode::StaleInput)
        );
        assert_eq!(
            live.snapshot().relative_change.value.is_some(),
            previous == 1.0 && next.is_some()
        );
        split_and_continue(live, &settings);
    }
}

#[test]
fn actual_signed_zero_and_independent_mark_generation_roundtrip_exactly() {
    let settings = settings();
    let mut live = reducer(&settings);
    let mut mark = input(&settings, SourceRoute::MarkPrice, 1, 1000, 100.0);
    mark.header.sample.source.source_generation = 9;
    mark.header.sample.source.provenance = IdentityProvenance::PayloadVerified;
    live.apply(mark, 1005);
    live.apply(
        input(&settings, SourceRoute::CurrentOpenInterest, 1, 1500, -0.0),
        1505,
    );
    assert_eq!(
        live.snapshot().marked_quote_amount.value.unwrap().to_bits(),
        (-0.0f64).to_bits()
    );
    split_and_continue(live, &settings);
}

#[test]
fn actual_marked_overflow_with_absent_or_retained_inputs_roundtrips() {
    let settings = settings();
    for retain in [false, true] {
        let mut live = reducer(&settings);
        live.apply(input(&settings, SourceRoute::MarkPrice, 7, 4000, 2.0), 4005);
        if retain {
            live.apply(
                input(&settings, SourceRoute::CurrentOpenInterest, 1, 4500, 1.0),
                4505,
            );
        }
        live.apply(
            input(
                &settings,
                SourceRoute::CurrentOpenInterest,
                2,
                5000,
                f64::MAX,
            ),
            5005,
        );
        // Changed source accepts lower sequence/time and does not imply OI reset.
        let mut older_mark = input(&settings, SourceRoute::MarkPrice, 1, 3000, 3.0);
        older_mark.header.sample.source.source_generation = 2;
        assert_eq!(
            live.apply(older_mark, 5005),
            OpenInterestApplyOutcome::Applied
        );
        let snapshot = live.snapshot();
        assert_eq!(snapshot.marked_quote_amount.value, None);
        assert!(
            snapshot
                .marked_quote_amount
                .limitations
                .contains(LimitationCode::ArithmeticOverflow)
        );
        assert_eq!(snapshot.marked_inputs.is_some(), retain);
        if retain {
            assert_ne!(
                snapshot.marked_inputs.unwrap().current,
                snapshot.current.unwrap().identity
            );
            assert_ne!(
                snapshot.marked_inputs.unwrap().mark,
                Some(older_mark.header.sample)
            );
        }
        split_and_continue(live, &settings);
    }
}

#[test]
fn actual_generation_reset_and_rejected_inputs_keep_next_transition_identical() {
    let settings = settings();
    let mut live = reducer(&settings);
    live.apply(
        input(&settings, SourceRoute::CurrentOpenInterest, 7, 4000, 2.0),
        4005,
    );
    let mut reset = input(&settings, SourceRoute::CurrentOpenInterest, 0, 5000, 3.0);
    reset.header.sample.source.source_generation = 2;
    assert_eq!(
        live.apply(reset, 5005),
        OpenInterestApplyOutcome::ResetGeneration
    );
    assert_eq!(
        live.apply(reset, 5005),
        OpenInterestApplyOutcome::RejectedOrder
    );
    assert_eq!(
        live.apply(
            input(&settings, SourceRoute::CurrentOpenInterest, 8, 6000, 4.0),
            6005
        ),
        OpenInterestApplyOutcome::RejectedGeneration
    );
    split_and_continue(live, &settings);
}

#[test]
fn independent_cached_metadata_and_transient_raw_current_depth_are_not_normalized() {
    let settings = settings();
    let mut live = reducer(&settings);
    let mut quality = CurrentOpenInterestQuality::unavailable();
    quality.queue_capacity = 2;
    quality.queue_depth = 3;
    quality.queue_high_water = 0;
    quality.samples = 19;
    quality.last_sample_us = 7000;
    live.set_current_quality(quality);
    let mut history = HistoricalOpenInterestDatasetStatus::disabled();
    history.enabled = true; // Independent cached state can lag Settings enablement.
    history.received_rows = 1;
    history.persisted_rows = 50;
    history.lost_rows = 99;
    history.last_receive_time_us = 500;
    history.age_us = 333;
    history
        .source_limitations
        .insert(LimitationCode::DatasetOnly);
    live.set_history_status(history);
    assert!(
        !live
            .export_continuation(&settings, CUT)
            .unwrap()
            .is_genuinely_empty()
    );
    split_and_continue(live, &settings);
}

fn ready(settings: &SharedSettingsSnapshot) -> OpenInterestReducer {
    let mut live = reducer(settings);
    live.apply(
        input(settings, SourceRoute::MarkPrice, 1, 1000, 100.0),
        1005,
    );
    live.apply(
        input(settings, SourceRoute::CurrentOpenInterest, 1, 2000, 2.0),
        2005,
    );
    live.apply(
        input(settings, SourceRoute::CurrentOpenInterest, 2, 3000, 3.0),
        3005,
    );
    live
}

#[test]
fn forged_state_rejection_precedes_construction_and_keeps_original_unchanged() {
    let settings = settings();
    let live = ready(&settings);
    let original = live.export_continuation(&settings, CUT).unwrap();
    type Mutation = (&'static str, fn(&mut OpenInterestContinuationState));
    let mutations: &[Mutation] = &[
        ("schema_version", |s| s.schema_version = 2),
        ("settings", |s| s.settings_fingerprint ^= 1),
        ("policy", |s| s.policy.metric_window_us += 1),
        ("current", |s| {
            s.current.as_mut().unwrap().open_interest_base = f64::NAN
        }),
        ("selected_mark", |s| {
            s.selected_mark.as_mut().unwrap().1 = f64::INFINITY
        }),
        ("current", |s| {
            s.current.as_mut().unwrap().observed_cadence_us = Some(0)
        }),
        ("current", |s| {
            s.current.as_mut().unwrap().identity.source.pair = PairIdentity::new("ETHUSDT").unwrap()
        }),
        ("current", |s| {
            s.current
                .as_mut()
                .unwrap()
                .identity
                .source
                .source_generation = 0
        }),
        ("current", |s| {
            s.current.as_mut().unwrap().identity.event_time_us = CUT + 1
        }),
        ("snapshot.schema_version", |s| s.snapshot.schema_version = 2),
        ("snapshot.current", |s| {
            s.snapshot.current.as_mut().unwrap().open_interest_base += 1.0
        }),
        ("snapshot.relative_change", |s| {
            s.snapshot.relative_change.value = Some(-2.0)
        }),
        ("snapshot.relative_change", |s| {
            s.snapshot.relative_change.identity.unit = v2_runtime_core::MeasurementUnit::QuoteAmount
        }),
        ("snapshot.relative_change", |s| {
            s.snapshot.relative_change.observed_at_us = CUT + 1
        }),
        ("snapshot.marked_quote_amount", |s| {
            s.snapshot.marked_quote_amount.value = Some(301.0)
        }),
        ("snapshot.relative_inputs", |s| {
            s.snapshot.relative_inputs.as_mut().unwrap().previous = None
        }),
        ("snapshot.marked_inputs", |s| {
            s.snapshot.marked_inputs.as_mut().unwrap().mark = None
        }),
        ("snapshot.current_quality", |s| {
            s.snapshot.current_quality.queue_capacity = 2;
            s.snapshot.current_quality.queue_depth = 4;
        }),
        ("snapshot.current_quality", |s| {
            s.snapshot.current_quality.last_sample_us = CUT + 1
        }),
        ("snapshot.history", |s| {
            s.snapshot.history.last_receive_time_us = CUT + 1
        }),
        ("snapshot.history", |s| {
            s.snapshot.history.limitations = LimitationSet::from_bits(1 << 63)
        }),
    ];
    for &(path, mutate) in mutations {
        let mut candidate = original;
        mutate(&mut candidate);
        let error = OpenInterestReducer::restore_continuation(candidate, &settings, CUT)
            .err()
            .expect(path);
        assert!(error.path.starts_with(path), "{path}: {error:?}");
        exact(live.export_continuation(&settings, CUT).unwrap(), original);
    }
}

#[test]
fn full_settings_and_boundary_are_checked_without_refreshing_or_mutating_live_state() {
    let settings = settings();
    let live = ready(&settings);
    let state = live.export_continuation(&settings, CUT).unwrap();
    assert_eq!(
        state.snapshot.relative_change.availability,
        ObservationAvailability::Authoritative
    );
    assert!(live.export_continuation(&settings, 2999).is_err());
    assert!(OpenInterestReducer::restore_continuation(state, &settings, 2999).is_err());
    let mut candidate = settings.candidate().clone();
    candidate.leverage += 1.0;
    let other = SettingsPort::new().apply(candidate).unwrap();
    assert!(OpenInterestReducer::restore_continuation(state, &other, CUT).is_err());
    exact(state, live.export_continuation(&settings, CUT).unwrap());
}

#[test]
fn signed_zero_duplicate_fields_cannot_alias_and_invalid_export_is_nonmutating() {
    let settings = settings();
    let mut live = reducer(&settings);
    live.apply(
        input(&settings, SourceRoute::CurrentOpenInterest, 0, 0, 0.0),
        5,
    );
    let mut state = live.export_continuation(&settings, CUT).unwrap();
    state.current.as_mut().unwrap().open_interest_base = -0.0;
    assert_eq!(
        OpenInterestReducer::restore_continuation(state, &settings, CUT)
            .err()
            .unwrap()
            .path,
        "snapshot.current"
    );
    let mut bad_quality = CurrentOpenInterestQuality::unavailable();
    bad_quality.queue_depth = 1;
    live.set_current_quality(bad_quality);
    let before = live.snapshot();
    assert!(live.export_continuation(&settings, CUT).is_err());
    assert_eq!(live.snapshot(), before);
}

#[test]
fn state_copy_is_fixed_bounded_and_keeps_the_original_settings_allocation() {
    fn require_copy<T: Copy>() {}
    require_copy::<OpenInterestContinuationState>();
    assert!(!std::mem::needs_drop::<OpenInterestContinuationState>());
    assert!(std::mem::size_of::<OpenInterestContinuationState>() <= 4096);
    let settings = settings();
    let original = settings.clone();
    let live = ready(&settings);
    let state = live.export_continuation(&settings, CUT).unwrap();
    let _restored = OpenInterestReducer::restore_continuation(state, &settings, CUT).unwrap();
    assert!(std::sync::Arc::ptr_eq(&settings, &original));
}
