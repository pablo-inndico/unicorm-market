//! Pure falsification: no actors, clocks, sleep, sockets or files.
use super::*;
use v2_runtime_core::{SettingsCandidate, SettingsPort};
fn settings() -> SharedSettingsSnapshot {
    SettingsPort::new()
        .apply(SettingsCandidate::minimal("BTCUSDT"))
        .unwrap()
}
fn point(wall: u64, cpu: u64) -> Point {
    Point {
        wall_us: wall,
        cpu_us: Some(cpu),
    }
}
fn sample(tick: u64, previous: Option<Previous>) -> Sample {
    let w = tick * 100;
    let c = tick * 10;
    Sample {
        tick,
        deadline_us: w + 20,
        previous,
        before_sleep: point(w + 10, c + 1),
        after_sleep: point(w + 20, c + 2),
        emit_begin: point(w + 22, c + 3),
        emit_end: point(w + 40, c + 4),
        peer_begin: point(w + 42, c + 5),
        peer_end: point(w + 50, c + 6),
        slept: true,
        emitted: 1,
        deferrals: 0,
    }
}
#[test]
fn intervals_keep_literal_wall_and_paired_cpu_without_subtraction() {
    let s = settings();
    let mut st = State::new(s.clone());
    let raw = sample(0, None);
    let r = st.record(&s, raw).unwrap();
    assert_eq!(r.raw, raw);
    assert_eq!(st.summary.first, Some(r));
    assert_eq!(st.summary.last, Some(r));
    assert_eq!(
        r.sleep,
        Span {
            wall_us: 10,
            cpu_us: Some(1)
        }
    );
    assert_eq!(
        r.emission,
        Span {
            wall_us: 18,
            cpu_us: Some(1)
        }
    );
    assert_eq!(
        r.peer,
        Span {
            wall_us: 8,
            cpu_us: Some(1)
        }
    );
    assert_eq!((r.wake_late_us, r.active_cpu_us), (0, Some(4)));
}
#[test]
fn previous_work_keeps_both_endpoints_and_previous_tick_identity() {
    let s = settings();
    let mut st = State::new(s.clone());
    let first = sample(0, None);
    st.record(&s, first).unwrap();
    let mut next = sample(1, st.previous());
    next.deadline_us = 100;
    let r = st.record(&s, next).unwrap();
    assert_eq!(
        r.raw.previous,
        Some(Previous {
            tick: 0,
            begin: first.after_sleep,
            end: first.peer_end
        })
    );
    assert_eq!(
        r.previous_work,
        Some(Span {
            wall_us: 30,
            cpu_us: Some(4)
        })
    );
    assert_eq!((r.presleep_late_us, r.wake_late_us), (10, 20));
}
#[test]
fn sleep_not_needed_keeps_zero_literal_interval_and_slept_false() {
    let s = settings();
    let mut st = State::new(s.clone());
    let mut raw = sample(0, None);
    raw.slept = false;
    raw.before_sleep = raw.after_sleep;
    let r = st.record(&s, raw).unwrap();
    assert!(!r.raw.slept);
    assert_eq!(
        r.sleep,
        Span {
            wall_us: 0,
            cpu_us: Some(0)
        }
    );
}
#[test]
fn emission_delay_does_not_turn_into_wakeup_delay() {
    let s = settings();
    let mut st = State::new(s.clone());
    let mut raw = sample(0, None);
    raw.emit_end.wall_us = 200;
    raw.peer_begin.wall_us = 202;
    raw.peer_end.wall_us = 210;
    let r = st.record(&s, raw).unwrap();
    assert_eq!(r.emission.wall_us, 178);
    assert_eq!(r.wake_late_us, 0);
    assert_eq!(r.raw.emit_end.wall_us, 200);
}
#[test]
fn peer_delay_keeps_its_own_points_on_the_same_tick() {
    let s = settings();
    let mut st = State::new(s.clone());
    let mut raw = sample(0, None);
    raw.peer_end.wall_us = 1000;
    let r = st.record(&s, raw).unwrap();
    assert_eq!(r.peer.wall_us, 958);
    assert_eq!(r.raw.tick, 0);
    assert_eq!(r.emission.wall_us, 18);
}
#[test]
fn burst_group_preserves_emitted_count_and_actual_deferral_delta() {
    let s = settings();
    let mut st = State::new(s.clone());
    let mut raw = sample(0, None);
    raw.emitted = 2;
    raw.deferrals = 9;
    let r = st.record(&s, raw).unwrap();
    assert_eq!((r.raw.emitted, r.raw.deferrals), (2, 9));
    assert_eq!(
        (st.summary.records, st.summary.emitted, st.summary.deferrals),
        (1, 2, 9)
    );
}
#[test]
fn missing_cpu_is_none_and_never_a_zero_duration_or_certified_sample() {
    let s = settings();
    let mut st = State::new(s.clone());
    let mut raw = sample(0, None);
    raw.emit_end.cpu_us = None;
    let r = st.record(&s, raw).unwrap();
    assert_eq!(r.emission.cpu_us, None);
    assert!(st.summary.missing_cpu);
    assert_eq!(r.emission.wall_us, 18);
}
#[test]
fn backwards_wall_is_refused_without_clamping_or_record_mutation() {
    let s = settings();
    let mut st = State::new(s.clone());
    let mut raw = sample(0, None);
    raw.emit_end.wall_us = 21;
    let original = raw;
    assert_eq!(st.record(&s, raw), Err(Fault::Clock));
    assert_eq!(raw, original);
    assert_eq!(st.summary.records, 0);
    assert_eq!(st.fault, Some(Fault::Clock));
}
#[test]
fn backwards_cpu_is_refused_instead_of_saturating_to_zero() {
    let s = settings();
    let mut st = State::new(s.clone());
    let mut raw = sample(0, None);
    raw.emit_end.cpu_us = Some(2);
    assert_eq!(st.record(&s, raw), Err(Fault::CpuClock));
    assert_eq!(st.summary.records, 0);
}
#[test]
fn wrong_tick_or_previous_interval_cannot_be_linked_by_expected_arithmetic() {
    let s = settings();
    let mut st = State::new(s.clone());
    assert_eq!(st.record(&s, sample(1, None)), Err(Fault::Sequence));
    let mut st = State::new(s.clone());
    st.record(&s, sample(0, None)).unwrap();
    let mut raw = sample(1, st.previous());
    raw.previous.as_mut().unwrap().begin.wall_us += 1;
    assert_eq!(st.record(&s, raw), Err(Fault::Previous));
    assert_eq!(st.summary.records, 1);
    let mut st = State::new(s.clone());
    st.record(&s, sample(0, None)).unwrap();
    let mut raw = sample(1, st.previous());
    raw.before_sleep.wall_us = 49;
    assert_eq!(st.record(&s, raw), Err(Fault::Clock));
    assert_eq!(st.summary.records, 1);
}
#[test]
fn independent_maxima_never_mix_emission_and_peer_from_different_ticks() {
    let s = settings();
    let mut st = State::new(s.clone());
    let first = sample(0, None);
    st.record(&s, first).unwrap();
    let mut next = sample(1, st.previous());
    next.emit_end.wall_us = 130;
    next.peer_begin.wall_us = 132;
    next.peer_end.wall_us = 190;
    st.record(&s, next).unwrap();
    assert_eq!(st.summary.first.unwrap().raw, first);
    assert_eq!(st.summary.last.unwrap().raw, next);
    assert_eq!(st.summary.worst[3].unwrap().raw, first);
    assert_eq!(st.summary.worst[4].unwrap().raw, next);
    assert_eq!(st.summary.worst[4].unwrap().raw.previous.unwrap().tick, 0);
}
#[test]
fn counter_overflow_refuses_before_partial_acceptance_or_wrapping() {
    let s = settings();
    let mut st = State::new(s.clone());
    st.summary.emitted = u64::MAX;
    assert_eq!(st.record(&s, sample(0, None)), Err(Fault::Overflow));
    assert_eq!(st.summary.records, 0);
    assert_eq!(st.summary.emitted, u64::MAX);
    assert!(st.previous().is_none());
}
#[test]
fn empty_and_first_tick_have_no_fabricated_history_and_fixed_storage() {
    let s = settings();
    let st = State::new(s.clone());
    assert!(Arc::ptr_eq(&st.settings, &s));
    assert_eq!(st.summary.records, 0);
    assert!(st.summary.worst.iter().all(Option::is_none));
    assert!(st.previous().is_none());
    assert!(st.summary.first.is_none() && st.summary.last.is_none());
    assert_eq!(
        st.summary.settings_identity,
        (s.revision(), s.fingerprint())
    );
    assert!(std::mem::size_of::<State>() <= 8192);
}
#[test]
fn equal_settings_in_a_different_arc_are_rejected() {
    let s = settings();
    let other = settings();
    let mut st = State::new(s.clone());
    assert_eq!(s.fingerprint(), other.fingerprint());
    assert_eq!(st.record(&other, sample(0, None)), Err(Fault::Settings));
    assert_eq!(st.summary.records, 0);
}
#[test]
fn an_early_wakeup_is_explicit_instead_of_a_zero_lateness_fallback() {
    let s = settings();
    let mut st = State::new(s.clone());
    let mut raw = sample(0, None);
    raw.after_sleep.wall_us = 19;
    assert_eq!(st.record(&s, raw), Err(Fault::EarlyWake));
    assert_eq!(st.fault, Some(Fault::EarlyWake));
    assert_eq!(st.summary.records, 0);
}
