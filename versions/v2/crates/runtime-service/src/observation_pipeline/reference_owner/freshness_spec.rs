use super::{ReferenceOwner, ReferenceOwnerError, continuation::ReferenceShellState};
use v2_market_observation::*;

#[path = "freshness_spec/fixture.rs"]
mod fixture;
use fixture::*;

fn close(actual: Option<f64>, expected: f64) {
    assert!((actual.expect("qualified value") - expected).abs() < 1e-8);
}

#[test]
fn idle_reference_expiry_reaches_combined_snapshot_without_expiring_fresh_trade_metrics() {
    let mut f = Fixture::new();
    f.seed(true);
    let before = f.publish();
    let original = before.reference.unwrap();
    close(original.mark_index_premium.metric.value, 10.0);
    let ordinal = f.owner.next_admission_ordinal;
    f.tick(EXPIRED);
    let after = f.publish();
    let current = after.reference.unwrap();
    assert_eq!(
        current.mark_index_premium.metric.availability,
        ObservationAvailability::Stale
    );
    assert_eq!(current.mark_index_premium.metric.value, None);
    assert!(
        current
            .mark_index_premium
            .metric
            .limitations
            .contains(LimitationCode::StaleInput)
    );
    assert_eq!(
        current.spot_perpetual_basis.metric.availability,
        ObservationAvailability::Authoritative
    );
    close(current.spot_perpetual_basis.metric.value, 5.0);
    assert_eq!(
        after.metrics, before.metrics,
        "fresh RPI metrics are independent"
    );
    assert!(
        after
            .metrics
            .iter()
            .all(|m| m.availability == ObservationAvailability::Authoritative)
    );
    assert_eq!(f.owner.next_admission_ordinal, ordinal);
    assert_eq!(current.published_at_us, EXPIRED);
    assert_eq!(current.periods.published_at_us, EXPIRED);
    facts_equal(&original, &current);
    assert_eq!(
        before.reference,
        Some(original),
        "a held publication is immutable"
    );
    assert_eq!(
        current.mark_index_premium.reference_input,
        original.mark_index_premium.reference_input
    );
    assert_eq!(
        current.mark_index_premium.comparison_input,
        original.mark_index_premium.comparison_input
    );
    assert_eq!(
        current.mark_index_premium.metric.identity,
        original.mark_index_premium.metric.identity
    );
}

#[test]
fn idle_trade_expiry_does_not_remove_fresh_mark_index_authority_or_raw_trade_facts() {
    let mut f = Fixture::new();
    f.seed(false);
    let before = f.publish();
    let baseline_reference = before
        .families
        .iter()
        .find(|row| row.family == ObservationFamily::ReferencePrice)
        .unwrap();
    assert_eq!(
        baseline_reference.availability,
        ObservationAvailability::Partial
    );
    assert!(
        baseline_reference
            .limitations
            .contains(&LimitationCode::PayloadIdentityMissing)
    );
    let original = before.reference.unwrap();
    f.tick(EXPIRED);
    let after = f.publish();
    let current = after.reference.unwrap();
    assert_eq!(
        current.spot_perpetual_basis.metric.availability,
        ObservationAvailability::Stale
    );
    assert_eq!(current.spot_perpetual_basis.metric.value, None);
    assert_eq!(
        current.mark_index_premium.metric.availability,
        ObservationAvailability::Authoritative
    );
    close(current.mark_index_premium.metric.value, 10.0);
    assert!(
        after
            .metrics
            .iter()
            .all(|m| m.availability == ObservationAvailability::Stale)
    );
    facts_equal(&original, &current);
    for family in [
        ObservationFamily::ExecutedTrade,
        ObservationFamily::ReferencePrice,
    ] {
        let row = after
            .families
            .iter()
            .find(|row| row.family == family)
            .unwrap();
        let expected = if family == ObservationFamily::ExecutedTrade {
            ObservationAvailability::Stale
        } else {
            baseline_reference.availability
        };
        assert_eq!(row.availability, expected);
        if family == ObservationFamily::ReferencePrice {
            assert_eq!(row.limitations, baseline_reference.limitations);
        }
    }
}

#[test]
fn age_boundary_is_inclusive_and_repeated_timer_does_not_consume_an_admission() {
    let mut f = Fixture::new();
    f.seed(true);
    let ordinal = f.owner.next_admission_ordinal;
    f.tick(OLD + BUDGET);
    let boundary = f.owner.snapshot().unwrap();
    assert_eq!(
        boundary.mark_index_premium.metric.availability,
        ObservationAvailability::Authoritative
    );
    assert_eq!(
        boundary.mark_index_premium.metric.observed_at_us,
        OLD + BUDGET
    );
    f.tick(EXPIRED);
    let expired = f.owner.snapshot().unwrap();
    assert_eq!(expired.mark_index_premium.metric.value, None);
    assert_eq!(expired.mark_index_premium.metric.observed_at_us, EXPIRED);
    f.tick(EXPIRED);
    assert_eq!(f.owner.snapshot(), Some(expired));
    assert_eq!(f.owner.next_admission_ordinal, ordinal);
    f.admit(SourceRoute::MarkPrice, 2, EXPIRED + 1);
    let recovered = f.owner.snapshot().unwrap();
    close(recovered.mark_index_premium.metric.value, 10.0);
    assert_eq!(
        recovered.latest_admission.unwrap().admission_ordinal,
        ordinal
    );
}

#[test]
fn timer_cannot_rewind_assessment_and_resurrect_expired_authority() {
    let mut f = Fixture::new();
    f.seed(true);
    f.tick(EXPIRED);
    let before = ReferenceShellState::try_from((&f.owner, &f.settings, EXPIRED)).unwrap();
    assert_eq!(
        f.owner.on_timer(RECENT),
        Err(ReferenceOwnerError::InvalidState(
            ReferenceStateError::NonCausal
        ))
    );
    assert_eq!(
        ReferenceShellState::try_from((&f.owner, &f.settings, EXPIRED)).unwrap(),
        before
    );
}

#[test]
fn cold_timer_keeps_absent_snapshot_and_rejected_timer_keeps_all_state() {
    let mut f = Fixture::new();
    f.tick(OLD);
    assert_eq!(f.owner.snapshot(), None);
    assert_eq!(f.owner.next_admission_ordinal, 1);
    f.seed(true);
    let before = ReferenceShellState::try_from((&f.owner, &f.settings, RECENT)).unwrap();
    assert!(f.owner.on_timer(RECENT - 1).is_err());
    assert_eq!(
        ReferenceShellState::try_from((&f.owner, &f.settings, RECENT)).unwrap(),
        before
    );
}

#[test]
fn refreshed_cache_round_trips_without_fabricating_admission_or_allowing_future_cut() {
    let mut f = Fixture::new();
    f.seed(true);
    let admission = f.owner.snapshot().unwrap().latest_admission;
    f.tick(EXPIRED);
    let state = ReferenceShellState::try_from((&f.owner, &f.settings, EXPIRED)).unwrap();
    assert_eq!(state.latest.unwrap().latest_admission, admission);
    assert_eq!(state.domain.last_admission, admission);
    assert_eq!(state.latest.unwrap().published_at_us, EXPIRED);
    let restored = ReferenceOwner::try_from((state.clone(), &f.settings, EXPIRED)).unwrap();
    assert_eq!(restored.snapshot(), f.owner.snapshot());
    assert_eq!(
        ReferenceShellState::try_from((&restored, &f.settings, EXPIRED)).unwrap(),
        state
    );
    assert!(ReferenceOwner::try_from((state.clone(), &f.settings, EXPIRED - 1)).is_err());
    let mut inverted = state;
    inverted.latest.as_mut().unwrap().published_at_us = RECENT - 1;
    inverted.latest.as_mut().unwrap().periods.published_at_us = RECENT - 1;
    assert!(ReferenceOwner::try_from((inverted, &f.settings, EXPIRED)).is_err());
}

#[test]
fn final_ordinal_partial_domain_rejects_timer_without_leaking_unpublished_fact() {
    let mut f = Fixture::new();
    f.seed(true);
    let original = f.owner.snapshot().unwrap();
    f.owner.next_admission_ordinal = u64::MAX;
    let input = f.input(SourceRoute::MarkPrice, 99, RECENT + 1);
    assert_eq!(
        f.owner.apply(input, RECENT + 1),
        Err(ReferenceOwnerError::AdmissionOverflow)
    );
    assert_eq!(f.owner.snapshot(), Some(original));
    assert!(f.owner.on_timer(EXPIRED).is_err());
    let current = f.owner.snapshot().unwrap();
    facts_equal(&original, &current);
    assert_eq!(current, original);
    assert_eq!(current.mark.unwrap().fact.identity.provider_sequence, 1);
    assert_eq!(f.owner.next_admission_ordinal, u64::MAX);
    let state = ReferenceShellState::try_from((&f.owner, &f.settings, EXPIRED)).unwrap();
    assert_eq!(
        state.domain.last_admission.unwrap().admission_ordinal,
        u64::MAX
    );
    assert_eq!(
        ReferenceOwner::try_from((state, &f.settings, EXPIRED))
            .unwrap()
            .snapshot(),
        Some(current)
    );
}
