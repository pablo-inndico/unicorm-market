use crate::continuation::*;

fn instance(epoch: u64) -> ContinuationInstanceId {
    ContinuationInstanceId::new(7, epoch).unwrap()
}

#[test]
fn in_flight_turn_cannot_be_exported_as_a_completed_boundary() {
    let mut clock = ProcessingClock::new(instance(1));
    assert_eq!(clock.current_fence().unwrap().ordinal(), 0);
    let ticket = clock.begin().unwrap();
    assert_eq!(
        clock.current_fence(),
        Err(ContinuationError::TransitionInFlight)
    );
    let fence = clock.complete(ticket).unwrap();
    assert_eq!(fence.instance(), instance(1));
    assert_eq!(fence.ordinal(), 1);
    assert_eq!(clock.current_fence(), Ok(fence));
}

#[test]
fn wrong_instance_ticket_permanently_invalidates_the_receiving_clock() {
    let mut first = ProcessingClock::new(instance(1));
    let mut second = ProcessingClock::new(instance(2));
    let first_ticket = first.begin().unwrap();
    let second_ticket = second.begin().unwrap();
    assert_eq!(
        first.complete(second_ticket),
        Err(ContinuationError::UnexpectedTicket)
    );
    assert_eq!(
        first.complete(first_ticket),
        Err(ContinuationError::ClockInvalidated)
    );
    assert_eq!(
        first.current_fence(),
        Err(ContinuationError::ClockInvalidated)
    );
    assert_eq!(
        second.current_fence(),
        Err(ContinuationError::TransitionInFlight)
    );
}

#[test]
fn dropped_nested_and_aborted_turns_never_become_reusable_boundaries() {
    let mut clock = ProcessingClock::new(instance(1));
    {
        let _dropped_ticket = clock.begin().unwrap();
    }
    assert_eq!(
        clock.current_fence(),
        Err(ContinuationError::TransitionInFlight)
    );
    assert!(matches!(
        clock.begin(),
        Err(ContinuationError::TransitionInFlight)
    ));
    assert_eq!(
        clock.current_fence(),
        Err(ContinuationError::ClockInvalidated)
    );
    let mut aborted = ProcessingClock::new(instance(2));
    let ticket = aborted.begin().unwrap();
    aborted.invalidate();
    assert_eq!(
        aborted.complete(ticket),
        Err(ContinuationError::ClockInvalidated)
    );
    assert!(matches!(
        aborted.begin(),
        Err(ContinuationError::ClockInvalidated)
    ));
}

#[test]
fn ordinal_exhaustion_never_recycles_zero_or_the_last_ordinal() {
    let mut clock = ProcessingClock::from_fence(ProcessingFence::new(instance(1), u64::MAX - 1));
    let last = clock.begin().unwrap();
    assert_eq!(clock.complete(last).unwrap().ordinal(), u64::MAX);
    assert!(matches!(
        clock.begin(),
        Err(ContinuationError::OrdinalExhausted)
    ));
    assert_eq!(
        clock.current_fence(),
        Err(ContinuationError::ClockInvalidated)
    );
    assert!(matches!(
        clock.begin(),
        Err(ContinuationError::ClockInvalidated)
    ));
}

#[test]
fn a_stale_ordinal_or_completion_without_begin_cannot_finish_a_different_turn() {
    let id = instance(1);
    // Deliberately simulate an erroneous stale/forked producer using the same
    // declared instance. Even a matching ID cannot bypass expected ordinal.
    let mut stale = ProcessingClock::from_fence(ProcessingFence::new(id, 3));
    let stale_ticket = stale.begin().unwrap();
    let mut current = ProcessingClock::from_fence(ProcessingFence::new(id, 8));
    let current_ticket = current.begin().unwrap();
    assert_eq!(
        current.complete(stale_ticket),
        Err(ContinuationError::UnexpectedTicket)
    );
    assert_eq!(
        current.complete(current_ticket),
        Err(ContinuationError::ClockInvalidated)
    );
    let mut missing_begin = ProcessingClock::new(instance(2));
    let mut donor = ProcessingClock::new(instance(3));
    let donor_ticket = donor.begin().unwrap();
    assert_eq!(
        missing_begin.complete(donor_ticket),
        Err(ContinuationError::UnexpectedTicket)
    );
    assert_eq!(
        missing_begin.current_fence(),
        Err(ContinuationError::ClockInvalidated)
    );
}

#[test]
fn closed_codes_instances_and_empty_origin_metadata_do_not_guess_defaults() {
    for role in ContinuationOwnerRole::ALL {
        assert_eq!(ContinuationOwnerRole::from_code(role.code()), Ok(role));
    }
    for value in [BoundaryOrigin::GenuineEmpty, BoundaryOrigin::Inherited] {
        assert_eq!(BoundaryOrigin::from_code(value.code()), Ok(value));
    }
    for value in [CoveragePrecision::Exact, CoveragePrecision::LowerBound] {
        assert_eq!(CoveragePrecision::from_code(value.code()), Ok(value));
    }
    for code in [0, 4, u16::MAX] {
        assert!(ContinuationOwnerRole::from_code(code).is_err());
    }
    for code in [0, 3, u16::MAX] {
        assert!(BoundaryOrigin::from_code(code).is_err());
        assert!(CoveragePrecision::from_code(code).is_err());
    }
    for (nonce, epoch) in [(0, 0), (0, 1), (1, 0)] {
        assert_eq!(
            ContinuationInstanceId::new(nonce, epoch),
            Err(ContinuationError::ZeroInstanceComponent)
        );
    }
    let id = instance(1);
    assert_eq!((id.process_nonce(), id.owner_epoch()), (7, 1));
    assert_eq!(
        BoundaryOrigin::GenuineEmpty.validate_at(ProcessingFence::new(id, 0)),
        Ok(())
    );
    assert_eq!(
        BoundaryOrigin::GenuineEmpty.validate_at(ProcessingFence::new(id, 1)),
        Err(ContinuationError::InvalidEmptyOrigin)
    );
    assert_eq!(
        BoundaryOrigin::Inherited.validate_at(ProcessingFence::new(id, 1)),
        Ok(())
    );
}

#[test]
fn row_and_turn_counts_are_separate_and_overflow_is_an_explicit_lower_bound() {
    let mut coverage = HistoryCoverage::from_counts(u64::MAX - 1, 3, CoveragePrecision::Exact);
    coverage.record_omission(2, 4);
    assert_eq!(coverage.omitted_rows(), u64::MAX);
    assert_eq!(coverage.omitted_transitions(), 7);
    assert_eq!(coverage.precision(), CoveragePrecision::LowerBound);
    coverage.record_omission(0, u64::MAX);
    assert_eq!(coverage.omitted_transitions(), u64::MAX);
    assert!(!coverage.is_complete());
}

#[test]
fn overlapping_summaries_never_double_count_as_exact_or_clear_prior_history() {
    let mut coverage = HistoryCoverage::default();
    assert!(coverage.is_complete());
    coverage.merge_lower_bound(HistoryCoverage::default());
    assert!(coverage.is_complete());
    coverage.record_omission(3, 2);
    let repeated = coverage;
    coverage.merge_lower_bound(repeated);
    assert_eq!(
        (coverage.omitted_rows(), coverage.omitted_transitions()),
        (3, 2)
    );
    assert_eq!(coverage.precision(), CoveragePrecision::LowerBound);
    coverage.record_omission(0, 0);
    coverage.merge_lower_bound(HistoryCoverage::default());
    assert_eq!(coverage.precision(), CoveragePrecision::LowerBound);
    let mut unknown = HistoryCoverage::new();
    unknown.mark_non_exact();
    assert!(!unknown.is_complete());
    unknown.merge_lower_bound(HistoryCoverage::default());
    assert_eq!(unknown.precision(), CoveragePrecision::LowerBound);
}

#[test]
fn exact_empty_evidence_is_neutral_without_discarding_known_precision() {
    let known = HistoryCoverage::from_counts(3, 2, CoveragePrecision::Exact);
    let mut left = known;
    left.merge_lower_bound(HistoryCoverage::default());
    assert_eq!(left, known);
    let mut right = HistoryCoverage::default();
    right.merge_lower_bound(known);
    assert_eq!(right, known);
    let mut unknown = HistoryCoverage::new();
    unknown.mark_non_exact();
    left.merge_lower_bound(unknown);
    assert_eq!(left.precision(), CoveragePrecision::LowerBound);
}
