//! Pure falsification of body identity, scope and incomplete-state handling.
use super::*;
#[path = "spec_fixture.rs"]
mod fixture;
use fixture::*;
#[test]
fn reported_identity_is_request_eleven_even_when_native_sequence_is_unreported() {
    let s = settings();
    let mut state = State::new(s.clone());
    start(&s, &mut state);
    let p = state.data.pending.unwrap();
    assert_eq!(
        p.identity,
        Identity::Reported {
            request: 11,
            period_end_us: 100
        }
    );
    assert_eq!(p.header.sample.provider_sequence, 0);
    assert_eq!(p.scope.unwrap().token, 42);
}
#[test]
fn quality_identity_keeps_assessment_and_optional_request_distinct() {
    let s = settings();
    let mut state = State::new(s.clone());
    let mut v = value(&s);
    v.header.data_class = DataClass::QualityMetadata;
    v.payload = P::TopTraderPositionQuality(TopTraderPositionQuality {
        assessment_sequence: 23,
        assessed_at_us: 100,
        kind: K::Healthy,
        request_sequence: Some(11),
        request_started_us: None,
        received_at_us: None,
        period_end_us: None,
        unknown_lineage_overflows: 0,
        sampler_reason: None,
        telemetry: None,
    });
    state
        .begin(
            &s,
            v,
            probe(F::TopTraderPositionRatio),
            0,
            point(10, Some(10)),
        )
        .unwrap();
    assert_eq!(
        state.data.pending.unwrap().identity,
        Identity::Quality {
            assessment: 23,
            kind: K::Healthy,
            request: Some(11)
        }
    );
}
#[test]
fn body_elapsed_is_literal_and_cpu_never_subtracts_waiting_wall_time() {
    let s = settings();
    let mut state = State::new(s.clone());
    let id = start(&s, &mut state);
    finish(&mut state, id, 7000, Some(17));
    let row = state.data.worst_wall[0].unwrap();
    assert_eq!(
        (row.body_wall_us, row.enclosing_cpu_us),
        (Some(7000), Some(7))
    );
    assert_eq!((row.completed_ordinal, state.data.completed), (Some(1), 1));
}
#[test]
fn body_end_alone_cannot_certify_parent_completion() {
    let s = settings();
    let mut state = State::new(s.clone());
    let id = start(&s, &mut state);
    state.end(id, 7000, point(7011, Some(17)));
    assert_eq!(state.data.completed, 0);
    assert!(state.data.worst_wall[0].is_none());
    assert!(state.data.pending.unwrap().completed_ordinal.is_none());
}
#[test]
fn a_different_parent_token_never_commits_even_if_ordinal_matches() {
    let s = settings();
    let mut state = State::new(s.clone());
    let id = start(&s, &mut state);
    state.end(id, 7000, point(7011, Some(17)));
    let (mut p, fence) = completed(F::TopTraderPositionRatio);
    p.last.as_mut().unwrap().progress.token = 43;
    state.complete(p, Some(fence));
    assert_eq!(state.data.completed, 0);
    assert_ne!(state.data.flags & BAD_SCOPE, 0);
}
#[test]
fn missing_cpu_remains_none_without_zero_duration_fabrication() {
    let s = settings();
    let mut state = State::new(s.clone());
    let id = start(&s, &mut state);
    finish(&mut state, id, 7000, None);
    assert_eq!(state.data.worst_wall[0].unwrap().enclosing_cpu_us, None);
    assert_ne!(state.data.flags & MISSING_CPU, 0);
}
#[test]
fn early_return_can_link_parent_but_not_a_completed_body_sample() {
    let s = settings();
    let mut state = State::new(s.clone());
    let id = start(&s, &mut state);
    state.interrupt(id);
    let (p, fence) = completed(F::TopTraderPositionRatio);
    state.complete(p, Some(fence));
    assert_eq!((state.data.parent_completed, state.data.completed), (1, 0));
    let row = state.data.last_incomplete.unwrap();
    assert!(row.interrupted && row.body_wall_us.is_none());
}
#[test]
fn equal_settings_values_in_a_different_arc_are_not_the_original_authority() {
    let s = settings();
    let other = settings();
    let mut state = State::new(s.clone());
    assert_eq!(s.fingerprint(), other.fingerprint());
    assert!(!Arc::ptr_eq(&s, &other));
    assert!(
        state
            .begin(
                &other,
                value(&s),
                probe(F::TopTraderPositionRatio),
                0,
                point(1, Some(1))
            )
            .is_none()
    );
    assert_ne!(state.data.flags & BAD_SETTINGS, 0);
}
#[test]
fn missing_scope_is_explicit_and_cannot_be_replaced_by_expected_arithmetic() {
    let s = settings();
    let mut state = State::new(s.clone());
    let id = state
        .begin(&s, value(&s), Probe::default(), 0, point(10, Some(10)))
        .unwrap();
    finish(&mut state, id, 7000, Some(17));
    assert_eq!(state.data.completed, 0);
    assert_ne!(state.data.flags & BAD_SCOPE, 0);
}
#[test]
fn unfinished_previous_input_stays_incomplete_when_a_new_body_arrives() {
    let s = settings();
    let mut state = State::new(s.clone());
    start(&s, &mut state);
    start(&s, &mut state);
    assert!(state.data.last_incomplete.unwrap().body_wall_us.is_none());
    assert_ne!(state.data.flags & INCOMPLETE, 0);
}
#[test]
fn a_backwards_phase_clock_is_flagged_instead_of_clamped() {
    let s = settings();
    let mut state = State::new(s.clone());
    let id = start(&s, &mut state);
    state.mark(id, Phase::OpenInterest, point(9, Some(9)));
    assert_ne!(state.data.flags & CLOCK, 0);
}
#[test]
fn witness_serial_overflow_refuses_without_wrapping() {
    let s = settings();
    let mut state = State::new(s.clone());
    state.data.started = u64::MAX;
    assert!(
        state
            .begin(
                &s,
                value(&s),
                probe(F::TopTraderPositionRatio),
                0,
                point(1, Some(1))
            )
            .is_none()
    );
    assert_eq!(state.data.started, u64::MAX);
    assert_ne!(state.data.flags & OVERFLOW, 0);
}
#[test]
fn recorder_lock_contention_returns_without_waiting_or_mutating_inputs() {
    let s = settings();
    let recorder = Recorder::new(s.clone());
    let held = recorder.state.lock().unwrap();
    assert!(recorder.begin(&s, value(&s), 0).is_none());
    assert_eq!(recorder.busy.load(Ordering::Relaxed), 1);
    drop(held);
}

#[test]
fn unreported_trade_sequence_never_becomes_a_f3_request_identity() {
    let s = settings();
    let mut state = State::new(s.clone());
    let mut v = value(&s);
    v.header.family = F::ExecutedTrade;
    v.header.data_class = DataClass::DirectMarketEvent;
    v.header.sample.source.route = SourceRoute::FuturesPublicTrade;
    v.payload = P::ExecutedTrade {
        side: v2_market_observation::TradeSide::Buy,
        price: 100.0,
        total_quantity: 1.0,
    };
    state
        .begin(&s, v, probe(F::ExecutedTrade), 0, point(10, Some(10)))
        .unwrap();
    assert_eq!(
        state.data.pending.unwrap().identity,
        Identity::Trade {
            native_sequence: None
        }
    );
}

#[test]
fn parent_ordinal_without_the_actual_matching_clock_instance_cannot_commit() {
    let s = settings();
    let mut state = State::new(s.clone());
    let id = start(&s, &mut state);
    state.end(id, 7000, point(7011, Some(17)));
    let (p, _) = completed(F::TopTraderPositionRatio);
    let mut other = ProcessingClock::new(ContinuationInstanceId::new(8, 1).unwrap());
    let ticket = other.begin().unwrap();
    other.complete(ticket).unwrap();
    state.complete(p, other.current_fence().ok());
    assert_eq!(state.data.completed, 0);
    assert_ne!(state.data.flags & BAD_SCOPE, 0);
}

#[test]
fn a_missing_actual_fence_cannot_be_replaced_by_the_probe_prediction() {
    let s = settings();
    let mut state = State::new(s.clone());
    let id = start(&s, &mut state);
    state.end(id, 7000, point(7011, Some(17)));
    let (p, _) = completed(F::TopTraderPositionRatio);
    state.complete(p, None);
    assert_eq!(state.data.completed, 0);
    assert_ne!(state.data.flags & BAD_SCOPE, 0);
}

#[test]
fn worst_cpu_and_wall_keep_their_own_request_and_parent_identity() {
    let s = settings();
    let mut state = State::new(s.clone());
    let id = start(&s, &mut state);
    finish(&mut state, id, 7000, Some(17));
    let mut v = value(&s);
    let P::TopTraderPositionRatioDetails(ref mut d) = v.payload else {
        unreachable!()
    };
    d.request_sequence = 12;
    let mut p = probe(F::TopTraderPositionRatio);
    p.current.as_mut().unwrap().token = 43;
    p.current.as_mut().unwrap().before_ordinal = 1;
    let id = state.begin(&s, v, p, 30, point(10, Some(10))).unwrap();
    state.end(id, 1000, point(1011, Some(30)));
    let (mut p, _) = completed(F::TopTraderPositionRatio);
    p.last.as_mut().unwrap().progress.token = 43;
    p.last.as_mut().unwrap().progress.before_ordinal = 1;
    p.last.as_mut().unwrap().completed_ordinal = Some(2);
    state.complete(p, Some(fixture::fence_at(2)));
    assert_eq!(
        state.data.worst_wall[0].unwrap().identity,
        Identity::Reported {
            request: 11,
            period_end_us: 100
        }
    );
    assert_eq!(
        state.data.worst_cpu[0].unwrap().identity,
        Identity::Reported {
            request: 12,
            period_end_us: 100
        }
    );
    assert_eq!(state.data.worst_wall[0].unwrap().enclosing_cpu_us, Some(7));
}

#[test]
fn completed_body_survives_guard_drop_before_parent_commit() {
    let s = settings();
    let mut state = State::new(s.clone());
    let id = start(&s, &mut state);
    state.end(id, 7000, point(7011, Some(17)));
    state.interrupt(id);
    let (p, fence) = completed(F::TopTraderPositionRatio);
    state.complete(p, Some(fence));
    assert_eq!((state.data.completed, state.data.interrupted), (1, 0));
    assert!(state.data.last_incomplete.is_none());
}
