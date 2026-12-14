use v2_operation_settings::ExposureSettings;

use super::{ChangeKind, Exposure, RiskGate};
use crate::{ConvictionReading, Direction};

const S: u64 = 1_000_000;

fn keys() -> ExposureSettings {
    ExposureSettings {
        enabled: true,
        cap_quote: 100.0,
        min_change_us: 30_000_000,
        band_share: 0.0,
        min_history_us: 0,
        ..ExposureSettings::default()
    }
}

fn read(value: f64, rank: f64) -> ConvictionReading {
    ConvictionReading {
        value,
        rank: Some(rank),
        scores: vec![("thesis", 2.0 * value.signum())],
        typical: Some(0.05),
        ..ConvictionReading::default()
    }
}

#[test]
fn it_opens_in_the_top_tenth_and_grows_toward_the_cap() {
    let mut exposure = Exposure::new(keys(), 5.0);
    assert!(
        exposure
            .observe(0, 100.0, &read(0.3, 0.85), RiskGate::default())
            .is_none()
    );
    let open = exposure
        .observe(S, 100.0, &read(0.3, 0.9), RiskGate::default())
        .expect("opens");
    assert_eq!(
        (open.kind, open.side, open.after_quote),
        (ChangeKind::Opened, Direction::Up, 25.0)
    );
    // At the 0.98 quantile the target is the cap, after min_change.
    assert!(
        exposure
            .observe(2 * S, 101.0, &read(0.5, 0.99), RiskGate::default())
            .is_none(),
        "too soon"
    );
    let add = exposure
        .observe(40 * S, 101.0, &read(0.5, 0.99), RiskGate::default())
        .expect("adds");
    assert_eq!((add.kind, add.after_quote), (ChangeKind::Added, 100.0));
    // Average entry: 25 at 100 and 75 at 101.
    assert!((add.average_entry - 100.75).abs() < 1e-9);
}

#[test]
fn risk_against_holds_an_increase_but_not_a_reduction() {
    let mut exposure = Exposure::new(keys(), 5.0);
    exposure.observe(0, 100.0, &read(0.3, 0.9), RiskGate::default());
    assert!(
        exposure
            .observe(40 * S, 100.0, &read(0.5, 0.99), against())
            .is_none()
    );
    exposure.observe(80 * S, 100.0, &read(0.5, 0.99), RiskGate::default());
    let cut = exposure
        .observe(120 * S, 99.0, &read(0.1, 0.5), against())
        .expect("reduces");
    assert_eq!((cut.kind, cut.after_quote), (ChangeKind::Reduced, 25.0));
    // 75 sold one percent lower: -0.75 realised.
    assert!((cut.realised_quote + 0.75).abs() < 1e-9);
}

#[test]
fn a_conviction_that_turns_closes_it_and_a_pause_follows() {
    let mut exposure = Exposure::new(keys(), 5.0);
    exposure.observe(0, 100.0, &read(-0.3, 0.95), RiskGate::default());
    let close = exposure
        .observe(S, 99.0, &read(0.06, 0.2), RiskGate::default())
        .expect("closes");
    assert_eq!(
        (close.kind, close.side, close.after_quote),
        (ChangeKind::Closed, Direction::Down, 0.0)
    );
    // A short of 50 that gained one percent: +0.5 gross, fees 2 x 50 x 5 bps.
    assert!(
        (close.realised_quote - 0.5).abs() < 1e-9,
        "{}",
        close.realised_quote
    );
    assert!(
        (close.fees_quote - 0.05).abs() < 1e-9,
        "{}",
        close.fees_quote
    );
    assert!(
        exposure
            .observe(2 * S, 99.0, &read(0.5, 0.99), RiskGate::default())
            .is_none(),
        "cooldown"
    );
    assert!(
        exposure
            .observe(200 * S, 99.0, &read(0.5, 0.99), RiskGate::default())
            .is_some()
    );
}

fn against() -> RiskGate {
    RiskGate {
        role_net: Some(-0.4),
        ..RiskGate::default()
    }
}

#[test]
fn risk_vetoes_an_open_too() {
    let mut exposure = Exposure::new(keys(), 5.0);
    let wide = RiskGate {
        market_blocked: true,
        ..RiskGate::default()
    };
    assert!(exposure.observe(0, 100.0, &read(0.3, 0.95), wide).is_none());
    assert!(
        exposure
            .observe(0, 100.0, &read(0.3, 0.95), against())
            .is_none()
    );
    assert!(
        exposure
            .observe(0, 100.0, &read(0.3, 0.95), RiskGate::default())
            .is_some()
    );
}

#[test]
fn a_move_too_small_to_pay_the_costs_holds_the_open() {
    let mut exposure = Exposure::new(keys(), 5.0);
    let calm = RiskGate {
        no_room: true,
        ..RiskGate::default()
    };
    assert!(exposure.observe(0, 100.0, &read(0.3, 0.95), calm).is_none());
}

#[test]
fn inside_the_band_the_size_holds_and_a_small_dip_does_not_close() {
    let keys = ExposureSettings {
        band_share: 0.4,
        ..keys()
    };
    let mut exposure = Exposure::new(keys, 5.0);
    exposure.observe(0, 100.0, &read(0.5, 0.99), RiskGate::default());
    // 100 held; a target of 75 is inside the 40-dollar band.
    assert!(
        exposure
            .observe(40 * S, 100.0, &read(0.3, 0.97), RiskGate::default())
            .is_none()
    );
    // Slightly against, less than the day's typical 0.05: one step, held.
    let cut = exposure
        .observe(80 * S, 100.0, &read(-0.02, 0.3), RiskGate::default())
        .expect("cut");
    assert_eq!((cut.kind, cut.after_quote), (ChangeKind::Reduced, 25.0));
    assert!(
        exposure
            .observe(120 * S, 100.0, &read(-0.04, 0.4), RiskGate::default())
            .is_none()
    );
    let close = exposure
        .observe(160 * S, 100.0, &read(-0.06, 0.5), RiskGate::default())
        .expect("closes");
    assert_eq!(close.kind, ChangeKind::Closed);
}

#[test]
fn a_short_day_does_not_open() {
    let keys = ExposureSettings {
        min_history_us: 7_200 * S,
        ..keys()
    };
    let mut exposure = Exposure::new(keys, 5.0);
    let young = ConvictionReading {
        history_us: 1_200 * S,
        ..read(0.5, 0.99)
    };
    assert!(
        exposure
            .observe(0, 100.0, &young, RiskGate::default())
            .is_none()
    );
    let grown = ConvictionReading {
        history_us: 7_200 * S,
        ..read(0.5, 0.99)
    };
    assert!(
        exposure
            .observe(0, 100.0, &grown, RiskGate::default())
            .is_some()
    );
}
