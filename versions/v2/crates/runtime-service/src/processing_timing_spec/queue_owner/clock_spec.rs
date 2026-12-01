//! CPU observation must be lazy; missing CPU never becomes a fabricated zero.
use super::{clock::point_at, recorder::Recorder, spec_fixture::*, *};
use std::cell::Cell;
#[test]
fn wall_only_does_not_evaluate_a_panicking_native_probe() {
    let p = point_at(ClockMode::WallOnly, 17, || {
        panic!("CPU probe must stay unevaluated")
    });
    assert_eq!(p.cpu_us, None);
    assert_eq!(p.stamp, stamp(17));
    assert_eq!(p.thread, Some(std::thread::current().id()));
}
#[test]
fn all_wall_points_suppress_probe_side_effects() {
    let calls = Cell::new(0);
    for at in [10, 12, 15, 17, 20] {
        let p = point_at(ClockMode::WallOnly, at, || {
            calls.set(calls.get() + 1);
            Some(9)
        });
        assert_eq!(p.cpu_us, None);
    }
    assert_eq!(calls.get(), 0);
}
#[test]
fn full_mode_evaluates_once_and_preserves_native_value() {
    let calls = Cell::new(0);
    let p = point_at(ClockMode::Full, 17, || {
        calls.set(calls.get() + 1);
        Some(123)
    });
    assert_eq!(calls.get(), 1);
    assert_eq!(p.cpu_us, Some(123));
    assert_eq!(p.stamp, stamp(17));
    assert_eq!(p.thread, Some(std::thread::current().id()));
}
#[test]
fn full_native_unavailability_is_none_and_probe_runs_once() {
    let calls = Cell::new(0);
    let p = point_at(ClockMode::Full, 17, || {
        calls.set(calls.get() + 1);
        None
    });
    assert_eq!((p.cpu_us, calls.get()), (None, 1));
}
#[test]
fn wall_geometry_remains_complete_with_cpu_explicitly_missing() {
    let p = |at| point_at(ClockMode::WallOnly, at, || Some(9));
    let t = Times {
        constructed: stamp(5),
        send: Some(Bracket {
            before: p(10),
            after: p(12),
        }),
        pop: Some(Bracket {
            before: p(15),
            after: p(17),
        }),
        age: Some(Age {
            observed: p(20),
            literal_us: 15,
        }),
    };
    let b = derive(t).unwrap();
    assert!(b.missing_cpu && !b.missing_thread && b.quantized_clock_only);
    assert_eq!(
        (b.send_cpu_us, b.pop_cpu_us, b.post_pop_cpu_us),
        (None, None, None)
    );
    range(b.producer_held, 5, 7);
    range(b.receiver_wait, 3, 7);
    range(b.post_pop, 3, 5);
}
#[test]
fn full_point_thread_identity_still_rejects_cross_thread_pairing() {
    let before = point_at(ClockMode::Full, 10, || Some(1));
    let after = std::thread::spawn(|| point_at(ClockMode::Full, 12, || Some(2)))
        .join()
        .unwrap();
    assert_ne!(before.thread, after.thread);
    let t = Times {
        constructed: stamp(5),
        send: Some(Bracket { before, after }),
        pop: Some(Bracket {
            before: point_at(ClockMode::Full, 15, || Some(10)),
            after: point_at(ClockMode::Full, 17, || Some(11)),
        }),
        age: Some(Age {
            observed: point_at(ClockMode::Full, 20, || Some(12)),
            literal_us: 15,
        }),
    };
    assert_eq!(derive(t), Err(Fault::Thread));
}
#[test]
fn short_and_campaign_constructors_preserve_full_mode_and_entire_settings() {
    let s = settings();
    for r in [
        Recorder::new(s.clone(), Mode::Off),
        Recorder::new_campaign(s.clone()),
    ] {
        assert_eq!(r.clock_mode, ClockMode::Full);
        assert!(std::sync::Arc::ptr_eq(&r.settings, &s));
    }
}
