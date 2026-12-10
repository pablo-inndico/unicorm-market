#![cfg(test)]
use crate::{Direction, FirstPassageSample, PathOutcome, VirtualPath};

const S: u64 = 1_000_000;

fn path(direction: Direction) -> VirtualPath {
    VirtualPath::open(direction, 50_000.0, 30.0, 20.0, 0, 600 * S, 30 * S)
}

#[test]
fn target_and_stop_follow_the_signed_return() {
    let mut up = path(Direction::Up);
    assert_eq!(up.observe(S, 50_100.0), None); // +20 bps
    assert_eq!(up.observe(2 * S, 50_151.0), Some(PathOutcome::Target));
    let mut down = path(Direction::Down);
    assert_eq!(down.observe(S, 49_849.0), Some(PathOutcome::Target));
    let mut stopped = path(Direction::Up);
    assert_eq!(stopped.observe(S, 49_900.0), Some(PathOutcome::Stop));
    let mut short_stopped = path(Direction::Down);
    assert_eq!(short_stopped.observe(S, 50_100.0), Some(PathOutcome::Stop));
}

#[test]
fn the_deadline_closes_with_the_signed_return() {
    let mut down = path(Direction::Down);
    for step in 1..60 {
        assert_eq!(down.observe(step * 10 * S, 49_950.0), None);
    }
    let outcome = down.observe(600 * S, 49_950.0).unwrap();
    let PathOutcome::Timeout { return_bps } = outcome else {
        panic!("{outcome:?}");
    };
    assert!((return_bps - 10.0).abs() < 1e-9);
}

#[test]
fn a_long_unobserved_gap_censors_the_path() {
    let mut up = path(Direction::Up);
    assert_eq!(up.observe(10 * S, 50_010.0), None);
    // 31 s without a price: a barrier may have been crossed unseen.
    assert_eq!(
        up.observe(41 * S + 1, 50_010.0),
        Some(PathOutcome::Censored)
    );
}

#[test]
fn estimate_needs_the_minimum_sample_and_smooths_the_frequencies() {
    let mut sample = FirstPassageSample::new(100);
    for _ in 0..3 {
        sample.record(PathOutcome::Target);
    }
    for _ in 0..5 {
        sample.record(PathOutcome::Stop);
    }
    sample.record(PathOutcome::Timeout { return_bps: 4.0 });
    sample.record(PathOutcome::Timeout { return_bps: -2.0 });
    sample.record(PathOutcome::Censored); // never counted
    assert_eq!(sample.estimate(11), None);
    let estimate = sample.estimate(10).unwrap();
    assert_eq!(estimate.samples, 10);
    // Dirichlet(1, 1, 1) posterior mean: (n_k + 1) / (n + 3).
    assert!((estimate.target - 4.0 / 13.0).abs() < 1e-12);
    assert!((estimate.stop - 6.0 / 13.0).abs() < 1e-12);
    assert!((estimate.timeout - 3.0 / 13.0).abs() < 1e-12);
    assert!((estimate.mean_timeout_return_bps - 1.0).abs() < 1e-12);
    assert!((estimate.timeout_return_variance - 9.0).abs() < 1e-12);
}

#[test]
fn the_sample_keeps_only_the_most_recent_outcomes() {
    let mut sample = FirstPassageSample::new(4);
    for _ in 0..4 {
        sample.record(PathOutcome::Stop);
    }
    for _ in 0..4 {
        sample.record(PathOutcome::Target);
    }
    let estimate = sample.estimate(4).unwrap();
    assert!((estimate.target - 5.0 / 7.0).abs() < 1e-12);
    assert_eq!(estimate.mean_timeout_return_bps, 0.0);
}
