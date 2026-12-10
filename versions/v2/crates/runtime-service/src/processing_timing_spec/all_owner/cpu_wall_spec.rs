use super::*;
#[test]
fn absent_and_regressed_cpu_are_unknown_instead_of_zero() {
    let valid = Pair::between(100, Some(20), Some(35));
    assert_eq!((valid.cpu_us, valid.issue), (Some(15), None));
    for (begin, end) in [(None, Some(1)), (Some(1), None), (None, None)] {
        let missing = Pair::between(100, begin, end);
        assert_eq!(
            (missing.cpu_us, missing.issue),
            (None, Some(ClockIssue::Missing))
        );
    }
    let backwards = Pair::between(100, Some(35), Some(20));
    assert_eq!(
        (backwards.cpu_us, backwards.issue),
        (None, Some(ClockIssue::Regressed))
    );
}
#[test]
fn maxima_keep_companion_measurements_from_the_same_work() {
    let mut tracker = Tracker::default();
    tracker.record(1, 9000, false, Pair::between(8500, Some(0), Some(10)));
    tracker.record(2, 8000, true, Pair::between(9500, Some(10), Some(20)));
    tracker.record(3, 2000, false, Pair::between(2100, Some(20), Some(1520)));
    assert_eq!(tracker.count, 3);
    let literal = tracker.worst_literal.unwrap();
    assert_eq!((literal.ordinal, literal.pair.cpu_us), (1, Some(10)));
    let wall = tracker.worst_wall.unwrap();
    assert_eq!(
        (wall.ordinal, wall.literal_wall_us, wall.pair.cpu_us),
        (2, 8000, Some(10))
    );
    let cpu = tracker.worst_cpu.unwrap();
    assert_eq!(
        (cpu.ordinal, cpu.literal_wall_us, cpu.pair.wall_us),
        (3, 2000, 2100)
    );
    assert_eq!(
        Tracker::default().json()["worst_cpu"],
        serde_json::Value::Null
    );
}
#[test]
fn incomplete_duplicate_and_missing_clock_evidence_stays_invalid() {
    let mut tracker = Tracker::default();
    tracker.complete(1, 1, false);
    tracker.end();
    assert_eq!((tracker.count, tracker.invalid), (0, 2));
    tracker.begin();
    tracker.end();
    tracker.end();
    tracker.complete(2, 2, true);
    assert_eq!((tracker.count, tracker.invalid), (1, 3));
    tracker.record(3, 3, false, Pair::between(3, None, None));
    tracker.record(4, 4, false, Pair::between(4, Some(2), Some(1)));
    assert_eq!(
        (tracker.count, tracker.missing, tracker.regressed),
        (3, 1, 1)
    );
}
#[test]
fn native_pairs_and_fixed_updates_allocate_nothing() {
    use crate::observation_pipeline_spec::count_local_handoff_allocations;
    let _warm = Start::now().finish();
    let mut tracker = Tracker::default();
    let before = cpu_now().expect("native thread CPU clock unavailable");
    let elapsed = Instant::now();
    let (_, allocations) = count_local_handoff_allocations(|| {
        for ordinal in 1..=10_000 {
            tracker.begin();
            tracker.end();
            tracker.complete(ordinal, 0, false);
        }
    });
    let cpu = cpu_now().unwrap().checked_sub(before).unwrap();
    assert_eq!(
        (
            allocations,
            tracker.count,
            tracker.missing,
            tracker.regressed,
            tracker.invalid
        ),
        (0, 10_000, 0, 0, 0)
    );
    println!(
        "BODY_CLOCK_COST pairs=10000 cpu_us={cpu} wall_us={} allocations={allocations}",
        elapsed.elapsed().as_micros()
    );
}
#[test]
fn layout_growth_is_heap_bounded_and_actor_stack_is_not_charged_twice() {
    use super::super::distribution::Distribution;
    use super::super::{Recorder, ordinary::BodyGuard, rpi::RpiGuard, state};
    use std::mem::size_of;
    #[allow(dead_code)]
    struct OldWork {
        queue: Distribution,
        body: Distribution,
        begun: u64,
        ended: u64,
        completed: u64,
        early: u64,
        interrupted: u64,
        burst: u64,
        capture_bound: u64,
        capture_unbound: u64,
    }
    #[allow(dead_code)]
    struct OldRpiGuard {
        r: &'static Recorder,
        start: Instant,
    }
    let delta = size_of::<state::Work>() - size_of::<OldWork>();
    assert_eq!(delta, size_of::<Tracker>());
    assert!(delta <= 512);
    println!(
        "BODY_CLOCK_LAYOUT tracker={delta} rows=48 heap_extra={} pending={} owner={} recorder={} ordinary_guard={} rpi_guard={} prior_rpi_guard={} rpi_stack_extra={}",
        delta * 48,
        size_of::<state::Pending>(),
        size_of::<state::Owner>(),
        size_of::<Recorder>(),
        size_of::<BodyGuard>(),
        size_of::<RpiGuard>(),
        size_of::<OldRpiGuard>(),
        size_of::<RpiGuard>() - size_of::<OldRpiGuard>()
    );
}
