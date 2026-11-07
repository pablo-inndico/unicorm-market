use super::*;
use std::panic::{AssertUnwindSafe, catch_unwind};
use v2_market_observation::continuation::ContinuationInstanceId;
use v2_runtime_core::{SettingsCandidate, SettingsPort};
fn settings() -> SharedSettingsSnapshot {
    SettingsPort::new()
        .apply(SettingsCandidate::minimal("BTCUSDT"))
        .unwrap()
}
fn fence(n: u64) -> ProcessingFence {
    ProcessingFence::new(ContinuationInstanceId::new(1, 1).unwrap(), n)
}

#[test]
fn whole_unit_retains_actual_interval_cpu_identity_progress_and_gap() {
    let s = settings();
    let r = Recorder::new(s.clone(), true);
    let source = Some((ObservationFamily::ExecutedTrade, 77));
    let span = r
        .begin_at(&s, Some(fence(0)), Unit::Ordinary, source, 100, Some(10))
        .unwrap();
    assert_eq!(r.probe().current.unwrap().before_ordinal, 0);
    assert_eq!(r.probe().instance, Some(fence(0).instance()));
    span.finish_at(Some(fence(1)), 6000, Some(17));
    let snap = r.snapshot();
    assert_eq!(snap.settings_identity, (s.revision(), s.fingerprint()));
    assert_eq!((snap.flags, snap.missed_diagnostics), (0, 0));
    let summary = snap.summary.unwrap();
    let v = summary.last.unwrap();
    assert_eq!(summary.completed[Unit::Ordinary as usize], 1);
    assert_eq!(v.progress.source, source);
    assert_eq!(v.progress.begin_us, 100);
    assert_eq!((v.end_us, v.wall_us, v.cpu_us), (6000, 5900, Some(7)));
    assert_eq!(v.completed_ordinal, Some(1));
    assert_eq!(v.progress.gap_us, None);
    assert!(snap.available);
    let span = r
        .begin_at(&s, Some(fence(1)), Unit::Totals, None, 7000, None)
        .unwrap();
    span.finish_at(Some(fence(2)), 7010, None);
    let summary = r.snapshot().summary.unwrap();
    assert_eq!(summary.last.unwrap().progress.gap_us, Some(1000));
    assert_eq!(summary.last.unwrap().cpu_us, None);
    assert!(summary.worst_cpu[Unit::Totals as usize].is_none());
}

#[test]
fn dropped_span_is_interrupted_not_completed_and_drop_never_double_panics() {
    let s = settings();
    let r = Recorder::new(s.clone(), true);
    let error = catch_unwind(AssertUnwindSafe(|| {
        let _span = r
            .begin_at(&s, Some(fence(0)), Unit::Timer, None, 1, None)
            .unwrap();
        panic!("controlled diagnostic span interruption");
    }));
    assert!(error.is_err());
    let snapshot = r.snapshot().summary.unwrap();
    assert_eq!(snapshot.interrupted, 1);
    assert_eq!(snapshot.completed, [0; 6]);
    assert!(snapshot.last.is_none() && snapshot.current.is_none());
    let span = r
        .begin_at(&s, Some(fence(0)), Unit::Loss, None, 2, None)
        .unwrap();
    let held = r.data.lock().unwrap();
    drop(span);
    drop(held);
    assert_ne!(r.snapshot().flags & BUSY, 0);
    assert_eq!(r.snapshot().summary.unwrap().interrupted, 1);
}

#[test]
fn busy_poisoned_mixed_missing_and_disabled_are_explicit_never_fabricated_zero() {
    let s = settings();
    let disabled = Recorder::new(s.clone(), false);
    assert!(
        disabled
            .begin(&s, Some(fence(0)), Unit::Audit, None)
            .is_none()
    );
    assert!(!disabled.probe().available && disabled.snapshot().summary.is_none());
    let busy = Recorder::new(s.clone(), true);
    busy.begin_at(&s, Some(fence(0)), Unit::Totals, None, 0, None)
        .unwrap()
        .finish_at(Some(fence(1)), 1, None);
    let held = busy.data.lock().unwrap();
    let p = busy.probe();
    assert!(!p.available && p.last.is_none());
    assert_ne!(p.flags & BUSY, 0);
    drop(held);
    assert!(busy.probe().available);
    let poisoned = Recorder::new(s.clone(), true);
    let _ = catch_unwind(AssertUnwindSafe(|| {
        let _g = poisoned.data.lock().unwrap();
        panic!("controlled diagnostic lock poison");
    }));
    let p = poisoned.probe();
    assert!(!p.available);
    assert_ne!(p.flags & POISONED, 0);
    let mixed = Recorder::new(s.clone(), true);
    let copy = Arc::new((*s).clone());
    assert!(
        mixed
            .begin(&copy, Some(fence(0)), Unit::Audit, None)
            .is_none()
    );
    assert!(!mixed.probe().available);
    assert_ne!(mixed.snapshot().flags & MIXED, 0);
    let missing = Recorder::new(s.clone(), true);
    assert!(missing.begin(&s, None, Unit::Audit, None).is_none());
    assert!(!missing.probe().available);
    assert_ne!(missing.snapshot().flags & MISSING_CLOCK, 0);
}

#[test]
fn scope_instance_and_saturation_never_merge_or_wrap() {
    let s = settings();
    let r = Recorder::new(s.clone(), true);
    r.begin_at(&s, Some(fence(0)), Unit::Audit, None, 0, None)
        .unwrap()
        .finish_at(Some(fence(1)), 1, None);
    let other = ProcessingFence::new(ContinuationInstanceId::new(1, 2).unwrap(), 0);
    assert!(r.begin(&s, Some(other), Unit::Audit, None).is_none());
    assert_ne!(r.snapshot().flags & MIXED, 0);
    let r = Recorder::new(s.clone(), true);
    r.data.lock().unwrap().started = u64::MAX;
    assert!(r.begin(&s, Some(fence(0)), Unit::Audit, None).is_none());
    assert_ne!(r.snapshot().flags & SATURATED, 0);
    assert_eq!(r.snapshot().summary.unwrap().started, u64::MAX);
    let r = Recorder::new(s.clone(), true);
    r.data.lock().unwrap().completed[0] = u64::MAX;
    r.begin_at(&s, Some(fence(0)), Unit::Totals, None, 0, None)
        .unwrap()
        .finish_at(Some(fence(1)), 1, None);
    assert_eq!(r.snapshot().summary.unwrap().completed[0], u64::MAX);
    assert_ne!(r.snapshot().flags & SATURATED, 0);
}

#[test]
fn literal_unknown_cpu_and_real_sleep_remain_wall_evidence() {
    let s = settings();
    let r = Recorder::new(s.clone(), true);
    let span = r
        .begin(&s, Some(fence(0)), Unit::Publication, None)
        .unwrap();
    std::thread::sleep(std::time::Duration::from_millis(12));
    span.finish(Some(fence(1)));
    let p = r.probe();
    assert!(p.read_begin_us <= p.read_end_us);
    assert!(
        p.last.unwrap().wall_us >= 12000,
        "never subtract CPU from wall time"
    );
    let span = r
        .begin_at(&s, Some(fence(1)), Unit::Totals, None, 20000, Some(10))
        .unwrap();
    span.finish_at(Some(fence(2)), 21000, None);
    assert_eq!(r.probe().last.unwrap().cpu_us, None);
}

#[test]
fn empty_progress_is_unavailable_until_an_actual_owner_has_started() {
    let s = settings();
    let r = Recorder::new(s.clone(), true);
    assert!(
        !r.probe().available,
        "empty recorder is not observed owner progress"
    );
    let span = r
        .begin_at(&s, Some(fence(0)), Unit::Totals, None, 1, None)
        .unwrap();
    assert!(r.probe().available && r.probe().current.is_some());
    drop(span);
}

#[test]
fn absent_completed_clock_is_explicit_not_an_available_completed_fence() {
    let s = settings();
    let r = Recorder::new(s.clone(), true);
    r.begin_at(&s, Some(fence(0)), Unit::Totals, None, 1, None)
        .unwrap()
        .finish_at(None, 2, None);
    assert_ne!(r.snapshot().flags & MISSING_CLOCK, 0);
    assert!(!r.probe().available);
    assert!(
        r.snapshot()
            .summary
            .unwrap()
            .last
            .unwrap()
            .completed_ordinal
            .is_none()
    );
}

#[test]
fn wrong_completed_scope_never_becomes_a_completed_sample() {
    let s = settings();
    let r = Recorder::new(s.clone(), true);
    let wrong = ProcessingFence::new(ContinuationInstanceId::new(1, 2).unwrap(), 1);
    r.begin_at(&s, Some(fence(0)), Unit::Totals, None, 1, None)
        .unwrap()
        .finish_at(Some(wrong), 2, None);
    let snap = r.snapshot();
    assert_ne!(snap.flags & MIXED, 0);
    assert_eq!(snap.summary.unwrap().completed, [0; 6]);
    assert!(!r.probe().available);
}

#[test]
fn lost_completion_update_does_not_leave_a_false_inflight_unit_forever() {
    let s = settings();
    let r = Recorder::new(s.clone(), true);
    let span = r
        .begin_at(&s, Some(fence(0)), Unit::Ordinary, None, 1, None)
        .unwrap();
    let held = r.data.lock().unwrap();
    span.finish_at(Some(fence(1)), 2, None);
    drop(held);
    let snap = r.snapshot();
    assert_ne!(snap.flags & BUSY, 0);
    assert_eq!(snap.missed_diagnostics, 1);
    assert!(
        snap.summary.unwrap().current.is_none(),
        "a dropped diagnostic update must not invent permanent owner work"
    );
    let next = r.begin_at(&s, Some(fence(1)), Unit::Totals, None, 3, None);
    assert!(
        next.is_some(),
        "a missed diagnostic cannot permanently disable later progress"
    );
    drop(next);
}

#[test]
fn missed_begin_or_completion_cannot_turn_unrecorded_work_into_an_adjacent_gap() {
    for miss_begin in [true, false] {
        let s = settings();
        let r = Recorder::new(s.clone(), true);
        r.begin_at(&s, Some(fence(0)), Unit::Totals, None, 100, None)
            .unwrap()
            .finish_at(Some(fence(1)), 200, None);
        if miss_begin {
            let held = r.data.lock().unwrap();
            assert!(
                r.begin_at(&s, Some(fence(1)), Unit::Ordinary, None, 300, None)
                    .is_none()
            );
            drop(held);
        } else {
            let span = r
                .begin_at(&s, Some(fence(1)), Unit::Ordinary, None, 300, None)
                .unwrap();
            let held = r.data.lock().unwrap();
            span.finish_at(Some(fence(2)), 600, None);
            drop(held);
        }
        r.begin_at(&s, Some(fence(2)), Unit::Totals, None, 700, None)
            .unwrap()
            .finish_at(Some(fence(3)), 800, None);
        assert_eq!(
            r.probe().last.unwrap().progress.gap_us,
            None,
            "unrecorded work is not an adjacent gap (miss_begin={miss_begin})"
        );
        r.begin_at(&s, Some(fence(3)), Unit::Totals, None, 900, None)
            .unwrap()
            .finish_at(Some(fence(4)), 1000, None);
        assert_eq!(r.probe().last.unwrap().progress.gap_us, Some(100));
    }
}
