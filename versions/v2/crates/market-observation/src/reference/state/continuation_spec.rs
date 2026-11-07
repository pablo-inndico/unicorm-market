use super::{fixture::*, *};

#[test]
fn actual_older_period_confirmation_keeps_revision_and_kind_after_restore() {
    let s = settings();
    let mut live = reducer(&s);
    for (ordinal, start, receive, value) in [
        (1, 0, 400_000_000, 1.0),
        (2, 0, 410_000_000, 2.0),
        (3, PERIOD, 700_000_000, 3.0),
    ] {
        live.accept_provider_candidate(
            candidate(&s, start, ordinal, receive, value),
            ReferenceAdmission::new(receive, ordinal).unwrap(),
        )
        .unwrap();
    }
    let state = live.export_continuation(&s, CUT).unwrap();
    assert_eq!(
        state.periods.retained[1].unwrap().provider_period_revision,
        Some(2)
    );
    let mut restored = ReferenceObservationReducer::restore_continuation(state, &s, CUT).unwrap();
    let next = candidate(&s, 0, 4, 710_000_000, 2.0);
    let admission = ReferenceAdmission::new(710_000_000, 4).unwrap();
    let expected = live.accept_provider_candidate(next, admission).unwrap();
    assert_eq!(expected.provider_period_revision, Some(2));
    assert_eq!(
        expected.record_kind,
        super::super::super::ProviderBasisRecordKind::SameValueConfirmation
    );
    assert_eq!(
        restored.accept_provider_candidate(next, admission).unwrap(),
        expected,
        "actual older tuple/revision cannot be rebuilt from latest public snapshot"
    );
}

#[test]
fn actual_orphaned_off_grid_clock_and_frozen_ends_survive_restore() {
    let s = settings();
    let mut live = reducer(&s);
    for n in 1..=4 {
        live.accept_provider_candidate(
            candidate(
                &s,
                90_000_000 + n * 10_000_000,
                n,
                140_000_000 + n * 10_000_000,
                n as f64,
            ),
            ReferenceAdmission::new(140_000_000 + n * 10_000_000, n).unwrap(),
        )
        .unwrap();
    }
    let before = live.export_continuation(&s, CUT).unwrap();
    assert_eq!(
        before.periods.checkpoints.next_boundary_us,
        Some(400_000_000)
    );
    assert!(
        !before
            .periods
            .retained
            .iter()
            .flatten()
            .any(|p| p.period_start_us == 100_000_000)
    );
    let mut restored = ReferenceObservationReducer::restore_continuation(before, &s, CUT).unwrap();
    live.on_timer(600_000_000).unwrap();
    restored.on_timer(600_000_000).unwrap();
    let frozen = live.export_continuation(&s, CUT).unwrap();
    assert_eq!(
        frozen.periods.checkpoints.frozen[0].unwrap().period_end_us,
        400_000_000
    );
    assert!(400_000_000 > frozen.last_admission.unwrap().admission_time_us);
    exact(frozen, restored.export_continuation(&s, CUT).unwrap());
    let mut after_split =
        ReferenceObservationReducer::restore_continuation(frozen, &s, CUT).unwrap();
    let admission = ReferenceAdmission::new(900_000_000, 5).unwrap();
    assert_eq!(
        live.accept_timer(900_000_000, admission),
        after_split.accept_timer(900_000_000, admission)
    );
    exact(
        live.export_continuation(&s, CUT).unwrap(),
        after_split.export_continuation(&s, CUT).unwrap(),
    );
}

#[test]
fn actual_all_fact_slots_quality_periods_and_next_transitions_match_bitwise() {
    let s = settings();
    let mut live = full(&s);
    let state = live.export_continuation(&s, CUT).unwrap();
    assert_eq!(
        state.mark.unwrap().admission,
        state.index.unwrap().admission
    );
    assert!(state.funding.unwrap().fact.next_funding_time_us.unwrap() > CUT);
    assert_eq!(state.periods.retained.iter().flatten().count(), 3);
    assert_eq!(state.periods.checkpoints.frozen.iter().flatten().count(), 3);
    let mut restored = ReferenceObservationReducer::restore_continuation(state, &s, CUT).unwrap();
    exact(state, restored.export_continuation(&s, CUT).unwrap());
    for (n, start, time, value) in [
        (11, 0, 1_100_000_000, 2.0),
        (12, 3 * PERIOD, 1_300_000_000, 5.0),
        (13, 0, 1_400_000_000, 2.0),
    ] {
        let candidate = candidate(&s, start, n, time, value);
        let admission = ReferenceAdmission::new(time, n).unwrap();
        assert_eq!(
            live.accept_provider_candidate(candidate, admission),
            restored.accept_provider_candidate(candidate, admission)
        );
        exact(
            live.export_continuation(&s, CUT).unwrap(),
            restored.export_continuation(&s, CUT).unwrap(),
        );
    }
    let mut late = live.snapshot(CUT).spot_trade.unwrap().fact;
    late.identity = super::fixture::identity(
        &s,
        crate::MarketFamily::Spot,
        crate::SourceRoute::SpotPublicTrade,
        0,
        1_000_000,
    );
    late.identity.source.source_generation = 2;
    let admission = ReferenceAdmission::new(1_700_000_000, 16).unwrap();
    assert_eq!(
        live.accept_fact(ReferenceFact::SpotTrade(late), admission),
        restored.accept_fact(ReferenceFact::SpotTrade(late), admission)
    );
    live.on_timer(1_900_000_000).unwrap();
    restored.on_timer(1_900_000_000).unwrap();
    exact(
        live.export_continuation(&s, CUT).unwrap(),
        restored.export_continuation(&s, CUT).unwrap(),
    );
    let unchanged = live.export_continuation(&s, CUT).unwrap();
    assert!(
        !live
            .accept_timer(
                1_800_000_000,
                ReferenceAdmission::new(1_900_000_000, 17).unwrap()
            )
            .unwrap()
    );
    exact(unchanged, live.export_continuation(&s, CUT).unwrap());
}

#[test]
fn signed_zero_tuple_identity_is_not_normalized_during_restore() {
    let s = settings();
    let mut live = reducer(&s);
    let mut first = candidate(&s, 0, 1, 400_000_000, 0.0);
    first.absolute_basis = -0.0;
    first.basis_rate = -0.0;
    first.annualized_basis_rate = Some(-0.0);
    live.accept_provider_candidate(first, ReferenceAdmission::new(400_000_000, 1).unwrap())
        .unwrap();
    let state = live.export_continuation(&s, CUT).unwrap();
    let mut restored = ReferenceObservationReducer::restore_continuation(state, &s, CUT).unwrap();
    let mut confirm = first;
    confirm.identity.provider_sequence = 2;
    confirm.identity.receive_time_us = 410_000_000;
    let admission = ReferenceAdmission::new(410_000_000, 2).unwrap();
    assert_eq!(
        live.accept_provider_candidate(confirm, admission),
        restored.accept_provider_candidate(confirm, admission)
    );
    exact(
        live.export_continuation(&s, CUT).unwrap(),
        restored.export_continuation(&s, CUT).unwrap(),
    );
}

#[test]
fn finite_price_overflow_is_unavailable_and_preserves_state_and_input_provenance() {
    let s = settings();
    let mut live = reducer(&s);
    let mut spot = full(&s).snapshot(CUT).spot_trade.unwrap().fact;
    spot.identity = super::fixture::identity(
        &s,
        crate::MarketFamily::Spot,
        crate::SourceRoute::SpotPublicTrade,
        0,
        PERIOD - 10,
    );
    spot.price = f64::MIN_POSITIVE;
    let mut perp = full(&s).snapshot(CUT).perpetual_trade.unwrap().fact;
    perp.identity = super::fixture::identity(
        &s,
        crate::MarketFamily::UsdM,
        crate::SourceRoute::FuturesPublicTrade,
        0,
        PERIOD - 5,
    );
    perp.price = f64::MAX;
    live.accept_fact(
        ReferenceFact::SpotTrade(spot),
        ReferenceAdmission::new(PERIOD - 8, 1).unwrap(),
    )
    .unwrap();
    live.accept_fact(
        ReferenceFact::PerpetualTrade(perp),
        ReferenceAdmission::new(PERIOD - 3, 2).unwrap(),
    )
    .unwrap();
    live.on_timer(PERIOD).unwrap();
    let before = live.snapshot(CUT).periods.checkpoints[0].unwrap().basis;
    assert_eq!(before.metric.value, None);
    assert_eq!(
        before.metric.availability,
        crate::ObservationAvailability::Unavailable
    );
    assert!(
        before
            .metric
            .limitations
            .contains(crate::LimitationCode::ArithmeticOverflow)
    );
    assert_eq!(before.reference_input, Some(spot.identity));
    assert_eq!(before.comparison_input, Some(perp.identity));
    let state = live.export_continuation(&s, CUT).unwrap();
    let restored = ReferenceObservationReducer::restore_continuation(state, &s, CUT).unwrap();
    assert_eq!(
        restored.snapshot(CUT).periods.checkpoints[0].unwrap().basis,
        before
    );
    exact(state, restored.export_continuation(&s, CUT).unwrap());

    let mut corrupt = full(&s).export_continuation(&s, CUT).unwrap();
    corrupt.periods.checkpoints.frozen[0]
        .as_mut()
        .unwrap()
        .basis
        .metric
        .value = Some(f64::INFINITY);
    assert!(ReferenceObservationReducer::restore_continuation(corrupt, &s, CUT).is_err());
}

#[test]
fn finite_provider_rate_overflow_preserves_unavailable_reconciliation() {
    let s = settings();
    let mut live = reducer(&s);
    let snapshot = full(&s).snapshot(CUT);
    let spot = snapshot.spot_trade.unwrap();
    let perp = snapshot.perpetual_trade.unwrap();
    live.accept_fact(ReferenceFact::SpotTrade(spot.fact), spot.admission)
        .unwrap();
    live.accept_fact(ReferenceFact::PerpetualTrade(perp.fact), perp.admission)
        .unwrap();
    let mut candidate = candidate(&s, 0, 3, 400_000_000, 1.0);
    candidate.basis_rate = f64::MAX;
    live.accept_provider_candidate(candidate, ReferenceAdmission::new(400_000_000, 3).unwrap())
        .unwrap();
    let assessed = live.snapshot(CUT).periods.latest_reconciliation.unwrap();
    assert_eq!(assessed.metric.value, None);
    assert!(
        assessed
            .metric
            .limitations
            .contains(crate::LimitationCode::ArithmeticOverflow)
    );
    let state = live.export_continuation(&s, CUT).unwrap();
    let restored = ReferenceObservationReducer::restore_continuation(state, &s, CUT).unwrap();
    assert_eq!(
        restored
            .snapshot(CUT)
            .periods
            .latest_reconciliation
            .unwrap(),
        assessed
    );
    exact(state, restored.export_continuation(&s, CUT).unwrap());
}
