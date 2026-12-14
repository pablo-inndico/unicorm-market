#![cfg(test)]
//! The zone map states how far the nearest hot band is on each side. It
//! informs; it never chooses a side.
use std::sync::Arc;

use v2_operation_settings::{OperationCandidate, OperationSnapshot};

use crate::{PriceBand, ZoneError, ZoneMap, zone_map};

const NOW_US: u64 = 1_700_000_000_000_000;
const MID: f64 = 100.0;

fn settings() -> Arc<OperationSnapshot> {
    OperationCandidate::default().accept(1).unwrap()
}

/// A band 2 bps wide starting `from_bps` away from the mid; negative is below.
pub(super) fn band(from_bps: f64, resting_quote: f64) -> PriceBand {
    let (near, far) = (
        MID * (1.0 + from_bps / 10_000.0),
        MID * (1.0 + (from_bps + from_bps.signum() * 2.0) / 10_000.0),
    );
    PriceBand {
        low_price: near.min(far),
        high_price: near.max(far),
        resting_quote,
        persistence: 1.0,
        traded_quote: 0.0,
        liquidated_quote: 0.0,
        ..PriceBand::default()
    }
}

pub(super) fn map(bands: &[PriceBand]) -> ZoneMap {
    zone_map(bands, MID, NOW_US, &settings()).unwrap()
}

pub(super) fn near(actual: f64, expected: f64) {
    assert!((actual - expected).abs() < 1e-6, "{actual} != {expected}");
}

#[test]
fn the_nearest_hot_band_on_each_side_is_the_ceiling_and_the_floor() {
    let zones = map(&[
        band(30.0, 800.0),
        band(10.0, 1_000.0),
        band(-20.0, 600.0),
        band(-50.0, 900.0),
    ]);
    let (ceiling, floor) = (zones.ceiling().unwrap(), zones.floor().unwrap());
    near(ceiling.distance_bps(), 10.0);
    near(ceiling.strength(), 1.0);
    near(floor.distance_bps(), 20.0);
    near(floor.strength(), 0.6);
}

#[test]
fn a_band_cooler_than_the_gate_is_not_a_zone() {
    let zones = map(&[band(10.0, 400.0), band(30.0, 1_000.0), band(-20.0, 100.0)]);
    near(zones.ceiling().unwrap().distance_bps(), 30.0);
    assert_eq!(zones.floor(), None);
}

#[test]
fn heat_is_persistent_depth_plus_traded_plus_liquidated_notional() {
    let fleeting = PriceBand {
        persistence: 0.25,
        ..band(10.0, 1_000.0)
    };
    let traded = PriceBand {
        traded_quote: 300.0,
        liquidated_quote: 200.0,
        ..band(-10.0, 0.0)
    };
    let zones = map(&[fleeting, traded]);
    // 250 against 500: the fleeting ceiling holds half the heat of the floor.
    near(zones.ceiling().unwrap().strength(), 0.5);
    near(zones.floor().unwrap().strength(), 1.0);
}

#[test]
fn mirrored_bands_exchange_ceiling_and_floor() {
    let up = map(&[band(10.0, 1_000.0), band(-40.0, 700.0)]);
    let down = map(&[band(-10.0, 1_000.0), band(40.0, 700.0)]);
    near(
        up.ceiling().unwrap().distance_bps(),
        down.floor().unwrap().distance_bps(),
    );
    near(
        up.floor().unwrap().distance_bps(),
        down.ceiling().unwrap().distance_bps(),
    );
    near(
        up.ceiling().unwrap().strength(),
        down.floor().unwrap().strength(),
    );
    near(
        up.floor().unwrap().strength(),
        down.ceiling().unwrap().strength(),
    );
}

#[test]
fn the_band_holding_the_price_and_bands_too_far_are_ignored() {
    let around = PriceBand {
        low_price: 99.99,
        high_price: 100.01,
        ..band(1.0, 5_000.0)
    };
    let zones = map(&[around, band(250.0, 5_000.0), band(-15.0, 10.0)]);
    assert_eq!(zones.ceiling(), None);
    near(zones.floor().unwrap().distance_bps(), 15.0);
    near(zones.floor().unwrap().strength(), 1.0);
}

#[test]
fn the_map_is_deterministic_bounded_and_expires() {
    let bands = [band(10.0, 1_000.0), band(-20.0, 600.0)];
    let zones = map(&bands);
    assert_eq!(zones, map(&bands));
    let strength = zones.floor().unwrap().strength();
    assert!(strength > 0.0 && strength <= 1.0);
    assert_eq!(zones.observed_at_us(), NOW_US);
    assert_eq!(zones.expires_at_us(), NOW_US + 30_000_000);
    assert_eq!(zones.settings_fingerprint(), settings().fingerprint());
    assert!(zones.is_valid_at(NOW_US + 30_000_000));
    assert!(!zones.is_valid_at(NOW_US + 30_000_001));
    assert!(!zones.is_valid_at(NOW_US - 1));
}

#[test]
fn no_bands_is_an_empty_map_and_bad_input_is_refused() {
    let empty = map(&[]);
    assert_eq!((empty.ceiling(), empty.floor()), (None, None));
    let settings = settings();
    assert_eq!(
        zone_map(&[], 0.0, NOW_US, &settings),
        Err(ZoneError::InvalidPrice)
    );
    let inverted = PriceBand {
        low_price: 101.0,
        high_price: 100.5,
        ..band(10.0, 1.0)
    };
    let negative = PriceBand {
        traded_quote: -1.0,
        ..band(10.0, 1.0)
    };
    let unbounded = PriceBand {
        persistence: 1.5,
        ..band(10.0, 1.0)
    };
    for bad in [inverted, negative, unbounded] {
        assert_eq!(
            zone_map(&[bad], MID, NOW_US, &settings),
            Err(ZoneError::InvalidBand)
        );
    }
}

#[test]
fn under_refill_strength_a_band_that_puts_back_what_is_taken_outweighs_one_that_drains() {
    // Same heat, same holds; the ceiling replaced every hit of its four
    // tested visits, the floor none of them.
    let refilling = PriceBand {
        refilled: 4.0,
        refill_visits: 4,
        held: 2,
        ..band(10.0, 1_000.0)
    };
    let draining = PriceBand {
        refilled: 0.0,
        refill_visits: 4,
        held: 2,
        ..band(-10.0, 1_000.0)
    };
    // Off: the refill does not weigh; both have the same hold share.
    let off = map(&[refilling, draining]);
    near(off.ceiling().unwrap().strength(), 1.0);
    near(off.floor().unwrap().strength(), 1.0);
    near(off.ceiling().unwrap().stats().refill_share.unwrap(), 1.0);
    near(off.floor().unwrap().stats().refill_share.unwrap(), 0.0);
    // On: weights (4 + 1) / 6 against (0 + 1) / 6; the floor keeps a fifth
    // of the ceiling's heat, below `min_strength`, and is no longer a zone.
    let keys = OperationCandidate::parse("zones.refill_strength = true")
        .unwrap()
        .accept(1)
        .unwrap();
    let on = zone_map(&[refilling, draining], MID, NOW_US, &keys).unwrap();
    near(on.ceiling().unwrap().strength(), 1.0);
    assert_eq!(on.floor(), None);
    let untested = map(&[band(10.0, 1_000.0)]);
    assert_eq!(untested.ceiling().unwrap().stats().refill_share, None);
}
