#![cfg(test)]
use crate::{Direction, SweepDetector};
use v2_operation_settings::SweepSettings;

const MS: u64 = 1_000;

#[test]
fn a_one_sided_burst_across_prices_is_a_sweep() {
    let mut sweeps = SweepDetector::new(&SweepSettings::default());
    sweeps.push(0, Direction::Up, 50_000.0, 1.0);
    sweeps.push(10 * MS, Direction::Up, 50_003.0, 2.0);
    sweeps.push(20 * MS, Direction::Up, 50_006.0, 3.0);
    let reading = sweeps.reading(30 * MS).unwrap();
    assert_eq!(reading.direction, Direction::Up);
    assert!((reading.range_bps - 1.2).abs() < 1e-9);
    assert_eq!(
        (reading.quantity, reading.share, reading.prices),
        (6.0, 1.0, 3)
    );
}

#[test]
fn a_sell_sweep_measures_the_range_downward() {
    let mut sweeps = SweepDetector::new(&SweepSettings::default());
    sweeps.push(0, Direction::Down, 50_000.0, 1.0);
    sweeps.push(MS, Direction::Down, 49_996.0, 1.0);
    sweeps.push(2 * MS, Direction::Down, 49_990.0, 1.0);
    let reading = sweeps.reading(3 * MS).unwrap();
    assert_eq!(reading.direction, Direction::Down);
    assert!((reading.range_bps - 2.0).abs() < 1e-9);
}

#[test]
fn small_ranges_few_prices_and_two_sided_flow_are_not_sweeps() {
    let mut narrow = SweepDetector::new(&SweepSettings::default());
    narrow.push(0, Direction::Up, 50_000.0, 1.0);
    narrow.push(MS, Direction::Up, 50_000.1, 1.0);
    narrow.push(2 * MS, Direction::Up, 50_000.2, 1.0);
    assert_eq!(narrow.reading(3 * MS), None, "range below one basis point");

    let mut two_prices = SweepDetector::new(&SweepSettings::default());
    two_prices.push(0, Direction::Up, 50_000.0, 1.0);
    two_prices.push(MS, Direction::Up, 50_010.0, 1.0);
    assert_eq!(two_prices.reading(2 * MS), None, "only two distinct prices");

    let mut mixed = SweepDetector::new(&SweepSettings::default());
    mixed.push(0, Direction::Up, 50_000.0, 1.0);
    mixed.push(MS, Direction::Up, 50_005.0, 1.0);
    mixed.push(2 * MS, Direction::Up, 50_010.0, 1.0);
    mixed.push(3 * MS, Direction::Down, 50_009.0, 2.0);
    assert_eq!(mixed.reading(4 * MS), None, "aggressor share below 80 %");
}

#[test]
fn trades_older_than_the_window_are_forgotten() {
    let mut sweeps = SweepDetector::new(&SweepSettings::default());
    sweeps.push(0, Direction::Up, 50_000.0, 1.0);
    sweeps.push(MS, Direction::Up, 50_005.0, 1.0);
    sweeps.push(2 * MS, Direction::Up, 50_010.0, 1.0);
    assert!(sweeps.reading(400 * MS).is_some());
    assert_eq!(sweeps.reading(501 * MS), None);
}
