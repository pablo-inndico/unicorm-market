//! Fresh-local proofs; never configure the process-wide HTTP diagnostic.
use super::*;
#[path = "route_spec.rs"]
mod route_spec;

#[test]
fn returned_error_completes_its_stage_but_unfinished_work_stays_interrupted() {
    use Phase::*;
    use recorder::PairState;
    for (begin, end, next) in [
        (ResolverBuilderBegin, ResolverBuilderEnd, ResolverBuildBegin),
        (ResolverBuildBegin, ResolverBuildEnd, LookupBegin),
        (LookupBegin, LookupEnd, ClientBegin),
        (ClientBegin, ClientEnd, SendBegin),
    ] {
        let c = Context::new(Arc::new(Recorder::new(Instant::now(), &request()).unwrap()));
        c.begin(&request());
        c.recorder.note_at(begin, Instant::now());
        assert_eq!(
            c.recorder.snapshot().pair(begin, end, next),
            PairState::Interrupted
        );
        c.returned_error(end, &std::io::Error::other("returned stage error"));
        c.finish(Some(SampledFailureKind::Dns));
        let s = c.recorder.snapshot();
        assert_eq!(s.pair(begin, end, next), PairState::Complete);
        assert!(s.detail.is_some());
        assert_eq!(s.error_state, 2);
        assert_eq!(c.outcome.load(Ordering::Acquire), 5);
        assert!(!c.valid(&s), "completed error is not HTTP429 success");
    }
}

#[test]
fn absent_zero_and_shared_origin_are_distinct() {
    let origin = Instant::now();
    let r = Recorder::new(origin, &request()).unwrap();
    assert_eq!(r.snapshot().times[Phase::RequestBegin as usize], None);
    r.note_at(Phase::RequestBegin, origin);
    r.note_at(Phase::ServerAccept, origin + Duration::from_micros(17));
    let s = r.snapshot();
    assert_eq!(s.times[Phase::RequestBegin as usize], Some(0));
    assert_eq!(s.times[Phase::ServerAccept as usize], Some(17));
    assert!(
        !s.complete(),
        "server and request observations alone are incomplete"
    );
    assert!(std::mem::size_of::<Recorder>() + std::mem::size_of_val(&s) <= 4096);
}

#[test]
fn duplicate_phase_never_overwrites_original_evidence_or_reports_success() {
    let r = Recorder::new(Instant::now(), &request()).unwrap();
    r.note_us(Phase::RequestBegin, 0);
    r.note_us(Phase::RequestBegin, 99);
    let s = r.snapshot();
    assert_eq!(s.times[0], Some(0));
    assert_ne!(s.flags, 0);
    assert!(!s.complete());
}

#[test]
fn every_dto_field_participates_in_cohort_and_mixed_notes_are_invalid() {
    let original = request();
    for field in 0..6 {
        let r = Recorder::new(Instant::now(), &original).unwrap();
        let mut other = original.clone();
        match field {
            0 => other.url.push('x'),
            1 => other.source_revision += 1,
            2 => other.source_fingerprint += 1,
            3 => other.sampler_generation += 1,
            4 => other.request_sequence += 1,
            _ => other.provider_weight += 1,
        }
        assert!(!r.claim(&other), "mixed DTO field {field}");
        assert_ne!(r.snapshot().flags, 0);
        assert!(r.snapshot().cohort.matches(&original));
    }
    assert!(
        Recorder::new(Instant::now(), &original)
            .unwrap()
            .claim(&original)
    );
    let mut oversized = original;
    oversized.url = "x".repeat(257);
    assert!(Recorder::new(Instant::now(), &oversized).is_err());
}

#[test]
fn unavailable_or_overflowing_native_time_is_not_zero_or_a_complete_trace() {
    let origin = Instant::now();
    let r = Recorder::new(origin, &request()).unwrap();
    r.note_at(Phase::RequestBegin, origin - Duration::from_micros(1));
    assert_eq!(r.snapshot().times[0], None);
    assert_ne!(r.snapshot().flags, 0);
    let r = Recorder::new(origin, &request()).unwrap();
    r.note_us(Phase::RequestBegin, u128::from(u64::MAX) + 1);
    assert_eq!(r.snapshot().times[0], None);
    assert_ne!(r.snapshot().flags, 0);
}

#[test]
fn complete_slot_capture_requires_every_phase_and_retains_each_original_time() {
    let r = Recorder::new(Instant::now(), &request()).unwrap();
    for (i, phase) in Phase::ALL.into_iter().enumerate() {
        assert!(!r.snapshot().complete());
        r.note_us(phase, i as u128);
    }
    let s = r.snapshot();
    assert!(s.complete());
    for (i, time) in s.times.iter().enumerate() {
        assert_eq!(*time, Some(i as u64));
    }
    // Complete slots alone do not certify an actual HTTP result or deadline.
}

#[test]
fn unentered_interrupted_missing_and_complete_phase_pairs_stay_distinct() {
    use recorder::PairState;
    let r = Recorder::new(Instant::now(), &request()).unwrap();
    let classify = |r: &Recorder| {
        r.snapshot().pair(
            Phase::ResolverBuilderBegin,
            Phase::ResolverBuilderEnd,
            Phase::ResolverBuildBegin,
        )
    };
    assert_eq!(classify(&r), PairState::Unentered);
    r.note_us(Phase::ResolverBuilderBegin, 10);
    assert_eq!(classify(&r), PairState::Interrupted);
    r.note_us(Phase::ResolverBuildBegin, 20);
    assert_eq!(classify(&r), PairState::MissingInstrumentation);
    r.note_us(Phase::ResolverBuilderEnd, 15);
    assert_eq!(classify(&r), PairState::Complete);
    let r = Recorder::new(Instant::now(), &request()).unwrap();
    r.note_us(Phase::ResolverBuilderEnd, 0);
    assert_eq!(classify(&r), PairState::MissingInstrumentation);
    r.note_us(Phase::ResolverBuilderBegin, 1);
    assert_eq!(classify(&r), PairState::InvalidOrder);
    let mut interrupted = r.snapshot();
    interrupted.states[Phase::ResolverBuilderBegin as usize] = 1;
    interrupted.times[Phase::ResolverBuilderBegin as usize] = None;
    assert_eq!(
        interrupted.pair(
            Phase::ResolverBuilderBegin,
            Phase::ResolverBuilderEnd,
            Phase::ResolverBuildBegin
        ),
        PairState::Interrupted
    );
    assert!(!interrupted.complete());
}

#[test]
fn concurrent_notes_publish_once_and_preserve_the_winning_timestamp() {
    use std::sync::{Arc, Barrier};
    let r = Arc::new(Recorder::new(Instant::now(), &request()).unwrap());
    let start = Arc::new(Barrier::new(3));
    let joins: Vec<_> = [11, 22]
        .into_iter()
        .map(|time| {
            let (r, start) = (r.clone(), start.clone());
            std::thread::spawn(move || {
                start.wait();
                r.note_us(Phase::RequestBegin, time);
            })
        })
        .collect();
    start.wait();
    for join in joins {
        join.join().unwrap();
    }
    let s = r.snapshot();
    assert!(matches!(s.times[0], Some(11 | 22)));
    assert_eq!(s.states[0], 2);
    assert_ne!(s.flags, 0);
}

fn completed() -> Context {
    completed_route(ResolverRoute::Configured)
}
fn completed_route(route: ResolverRoute) -> Context {
    let origin = Instant::now();
    let recorder = Arc::new(Recorder::new(origin, &request()).unwrap());
    let context = Context::new(recorder.clone());
    context.begin(&request());
    context.observe_route(route);
    recorder.note_at(Phase::Deadline, origin + Duration::from_secs(2));
    for phase in Phase::ALL {
        if route == ResolverRoute::Numeric
            && (Phase::ResolverBuilderBegin as usize..=Phase::LookupEnd as usize)
                .contains(&(phase as usize))
        {
            continue;
        }
        if !matches!(
            phase,
            Phase::RequestBegin
                | Phase::Deadline
                | Phase::Headers
                | Phase::Outcome
                | Phase::Cleanup
        ) {
            recorder.note_at(phase, Instant::now());
        }
    }
    context.headers(429);
    context.finish(Some(SampledFailureKind::RateLimited));
    recorder.note_at(Phase::Cleanup, Instant::now());
    context
}

#[test]
fn cold_context_requires_actual_status_outcome_and_matching_origin() {
    let r = Arc::new(Recorder::new(Instant::now(), &request()).unwrap());
    for phase in Phase::ALL {
        r.note_us(phase, 0);
    }
    assert!(
        !Context::new(r.clone()).valid(&r.snapshot()),
        "slots alone are not a 429 outcome"
    );
    let c = completed();
    assert!(c.valid(&c.recorder.snapshot()));
    c.status.store(200, Ordering::Release);
    assert!(!c.valid(&c.recorder.snapshot()));
    let c = completed();
    c.outcome.store(3, Ordering::Release);
    assert!(!c.valid(&c.recorder.snapshot()));
    let c = completed();
    let mut foreign = c.recorder.snapshot();
    foreign.origin += Duration::from_micros(1);
    assert!(!c.valid(&foreign));
}

#[test]
fn full_slots_with_backwards_missing_or_overdeadline_phases_are_invalid() {
    let c = completed();
    let mut s = c.recorder.snapshot();
    s.times[Phase::LookupBegin as usize] = Some(2);
    s.times[Phase::LookupEnd as usize] = Some(0);
    assert!(!c.valid(&s));
    let mut s = c.recorder.snapshot();
    s.times[Phase::Outcome as usize] = Some(1);
    s.times[Phase::Deadline as usize] = Some(0);
    assert!(!c.valid(&s));
    let mut s = c.recorder.snapshot();
    s.times[Phase::Headers as usize] = None;
    assert!(!c.valid(&s));
}

#[test]
fn ordinary_hooks_leave_the_global_context_unconfigured() {
    assert!(CONFIG.get().is_none());
    begin(&request());
    note(Phase::LookupBegin);
    deadline(tokio::time::Instant::now() + Duration::from_secs(2));
    headers(429);
    note_error(&std::io::Error::other("no active diagnostic"));
    finish(Some(SampledFailureKind::RateLimited));
    assert!(CONFIG.get().is_none());
    let c = completed();
    let s = c.recorder.snapshot();
    println!(
        "fixed_phase_types_bytes={}",
        std::mem::size_of::<Recorder>()
            + std::mem::size_of_val(&s)
            + std::mem::size_of::<Context>()
            + std::mem::size_of_val(&CONFIG)
    );
    assert!(
        std::mem::size_of::<Recorder>()
            + std::mem::size_of_val(&s)
            + std::mem::size_of::<Context>()
            + std::mem::size_of_val(&CONFIG)
            <= 4096
    );
}

#[test]
fn successful_429_timeline_cannot_hide_an_unexpected_transport_error() {
    let c = completed();
    assert!(c.valid(&c.recorder.snapshot()));
    c.recorder.note_error(&std::io::Error::other(
        "unexpected independent transport failure",
    ));
    assert!(
        !c.valid(&c.recorder.snapshot()),
        "an actual 429 path has no fatal transport error"
    );
}
