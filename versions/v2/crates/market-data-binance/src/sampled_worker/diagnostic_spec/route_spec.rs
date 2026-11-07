//! Fresh-local route evidence; no actual HTTP diagnostic or global installation.
use super::*;
use recorder::PairState;

#[test]
fn explicit_routes_reject_unknown_duplicate_and_mixed_evidence() {
    let numeric = completed_route(ResolverRoute::Numeric);
    assert!(numeric.valid(&numeric.recorder.snapshot()));
    numeric.recorder.note_at(Phase::LookupBegin, Instant::now());
    assert!(!numeric.valid(&numeric.recorder.snapshot()));
    for code in [0, 255] {
        let unknown = completed();
        unknown.route.store(code, Ordering::Release);
        assert!(!unknown.valid(&unknown.recorder.snapshot()));
    }
    for initial in [ResolverRoute::Numeric, ResolverRoute::Configured] {
        for again in [ResolverRoute::Numeric, ResolverRoute::Configured] {
            let duplicate = completed_route(initial);
            duplicate.observe_route(again);
            assert!(!duplicate.valid(&duplicate.recorder.snapshot()));
        }
    }
}

#[test]
fn all_six_numeric_native_cells_require_absence_not_zero_or_writing() {
    let c = completed_route(ResolverRoute::Numeric);
    let s = c.recorder.snapshot();
    for phase in Phase::ALL.into_iter().filter(|p| {
        (Phase::ResolverBuilderBegin as usize..=Phase::LookupEnd as usize).contains(&(*p as usize))
    }) {
        assert_eq!(
            (s.states[phase as usize], s.times[phase as usize]),
            (0, None)
        );
        for (state, time) in [(2, Some(0)), (1, None), (0, Some(0))] {
            let mut bad = s.clone();
            bad.states[phase as usize] = state;
            bad.times[phase as usize] = time;
            assert!(!c.valid(&bad), "invalid native cell {phase:?}/{state}");
        }
    }
}

#[test]
fn numeric_and_configured_routes_keep_every_common_and_required_stage() {
    for route in [ResolverRoute::Numeric, ResolverRoute::Configured] {
        let c = completed_route(route);
        let s = c.recorder.snapshot();
        assert!(c.valid(&s));
        for (i, state) in s
            .states
            .iter()
            .enumerate()
            .filter(|(_, state)| **state == 2)
        {
            assert_eq!(*state, 2);
            let mut missing = s.clone();
            missing.states[i] = 0;
            missing.times[i] = None;
            assert!(!c.valid(&missing), "missing actual stage {i}/{route:?}");
        }
    }
}

#[test]
fn skipped_pair_reporting_applies_only_to_absent_native_resolver_stages() {
    use Phase::*;
    let c = completed_route(ResolverRoute::Numeric);
    let s = c.recorder.snapshot();
    for (begin, end, next) in [
        (ResolverBuilderBegin, ResolverBuilderEnd, ResolverBuildBegin),
        (ResolverBuildBegin, ResolverBuildEnd, LookupBegin),
        (LookupBegin, LookupEnd, ClientBegin),
    ] {
        assert_eq!(
            s.pair_for_route(begin, end, next, true),
            PairState::SkippedNumeric
        );
        let mut writing = s.clone();
        writing.states[begin as usize] = 1;
        assert_eq!(
            writing.pair_for_route(begin, end, next, true),
            PairState::Interrupted
        );
    }
    assert_eq!(
        s.pair_for_route(ClientBegin, ClientEnd, SendBegin, true),
        PairState::Complete
    );
    assert_eq!(
        s.pair(LookupBegin, LookupEnd, ClientBegin),
        PairState::MissingInstrumentation
    );
    let empty = Recorder::new(Instant::now(), &request())
        .unwrap()
        .snapshot();
    assert_eq!(
        empty.pair_for_route(RequestBegin, Deadline, ResolverBuilderBegin, true),
        PairState::Unentered
    );
}
