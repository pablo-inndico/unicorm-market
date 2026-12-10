#![cfg(test)]
use crate::{Direction, ResponseCurve, ResponseProbe};
use v2_operation_settings::{Horizons, ResponseSettings};

const SECOND: u64 = 1_000_000;

fn settings() -> ResponseSettings {
    ResponseSettings {
        min_candidates: 4,
        ..ResponseSettings::default()
    }
}

#[test]
fn a_probe_reports_each_horizon_once_in_order_with_the_signed_return() {
    let horizons = Horizons([1, 5, 15, 30, 60, 120, 300, 600]);
    let mut probe = ResponseProbe::open(Direction::Down, 100.0, 10 * SECOND);
    assert_eq!(probe.observe(10 * SECOND + 500_000, 99.0, &horizons), None);
    let first = probe.observe(11 * SECOND, 99.9, &horizons).unwrap();
    assert_eq!(first.0, 0);
    assert!((first.1 - 10.0).abs() < 1e-9, "a fall favours a short");
    assert_eq!(probe.observe(11 * SECOND, 99.9, &horizons), None);
    // One late observation serves every horizon it passed, one per call.
    let late = 10 * SECOND + 31 * SECOND;
    let reached: Vec<usize> = std::iter::from_fn(|| probe.observe(late, 100.1, &horizons))
        .map(|(index, _)| index)
        .collect();
    assert_eq!(reached, vec![1, 2, 3]);
    assert!(!probe.finished());
    let rest = std::iter::from_fn(|| probe.observe(700 * SECOND, 100.0, &horizons)).count();
    assert_eq!(rest, 4);
    assert!(probe.finished());
}

#[test]
fn a_curve_states_mean_and_error_only_on_enough_candidates() {
    let mut curve = ResponseCurve::default();
    for value in [1.0, 2.0, 3.0] {
        curve.record(2, value);
    }
    assert_eq!(curve.mean(2, 4), None);
    curve.record(2, 6.0);
    assert_eq!(curve.mean(2, 4), Some(3.0));
    // Sample variance 14/3; standard error sqrt(14/3/4).
    let error = curve.standard_error(2).unwrap();
    assert!((error - (14.0f64 / 12.0).sqrt()).abs() < 1e-12);
    assert_eq!(curve.count(2), 4);
    assert_eq!(curve.mean(3, 1), None);
}

#[test]
fn the_information_horizon_is_the_last_one_that_beats_the_control() {
    let (mut signal, mut control) = (ResponseCurve::default(), ResponseCurve::default());
    // The signal leads by 4 bps up to index 2 and by nothing afterwards.
    for index in 0..8 {
        let lead = if index <= 2 { 4.0 } else { 0.0 };
        for noise in [-1.0, 1.0, -1.0, 1.0] {
            signal.record(index, lead + noise);
            control.record(index, noise);
        }
    }
    assert_eq!(signal.information_horizon(&control, &settings()), Some(2));
    let (difference, error) = signal.advantage(&control, 0, 4).unwrap();
    assert!((difference - 4.0).abs() < 1e-12 && error > 0.0);
    assert_eq!(control.information_horizon(&control, &settings()), None);
    assert_eq!(
        ResponseCurve::default().information_horizon(&control, &settings()),
        None
    );
}
