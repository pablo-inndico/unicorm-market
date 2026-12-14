//! What the day did at a band changes how strong it is: holds make it
//! stronger, a break weaker, alike for ceilings and floors.
use super::spec::{band, map, near};
use crate::PriceBand;

fn visited(from_bps: f64, held: u32, broken: u32) -> PriceBand {
    PriceBand {
        held,
        broken,
        absorbed_quote: f64::from(held) * 50.0,
        ..band(from_bps, 1_000.0)
    }
}

#[test]
fn a_band_that_was_touched_and_held_is_stronger_than_an_untouched_one_of_the_same_depth() {
    let zones = map(&[visited(10.0, 3, 0), band(-10.0, 1_000.0)]);
    let (ceiling, floor) = (zones.ceiling().unwrap(), zones.floor().unwrap());
    near(ceiling.strength(), 1.0);
    // Hold shares: (3 + 1) / (3 + 0 + 2) against (0 + 1) / (0 + 0 + 2).
    near(floor.strength(), 0.5 / 0.8);
    let stats = ceiling.stats();
    assert_eq!((stats.held, stats.broken), (3, 0));
    near(stats.absorbed_quote, 150.0);
    near(stats.depth_ratio, 1.0);
    assert_eq!(floor.stats().held, 0);
}

#[test]
fn a_band_the_price_traded_through_loses_strength() {
    let held = map(&[visited(10.0, 2, 0), band(-10.0, 1_000.0)]);
    let broken = map(&[visited(10.0, 2, 2), band(-10.0, 1_000.0)]);
    // (2 + 1) / (2 + 0 + 2) = 0.75 falls to (2 + 1) / (2 + 2 + 2) = 0.5,
    // the share of an untouched band.
    near(held.floor().unwrap().strength(), 0.5 / 0.75);
    near(broken.ceiling().unwrap().strength(), 1.0);
    near(broken.floor().unwrap().strength(), 1.0);
    // Broken more often than held: weaker than untouched, here no zone.
    let weak = map(&[visited(10.0, 0, 3), band(-10.0, 1_000.0)]);
    assert_eq!(weak.ceiling(), None);
}

#[test]
fn ceilings_and_floors_are_read_by_the_same_rule() {
    let above = map(&[visited(10.0, 2, 1), band(-20.0, 700.0), band(40.0, 300.0)]);
    let below = map(&[visited(-10.0, 2, 1), band(20.0, 700.0), band(-40.0, 300.0)]);
    assert_eq!(above.ceiling(), below.floor());
    assert_eq!(above.floor(), below.ceiling());
    assert_eq!(
        above,
        map(&[visited(10.0, 2, 1), band(-20.0, 700.0), band(40.0, 300.0)])
    );
}

#[test]
fn the_depth_of_a_zone_is_stated_against_the_mean_of_the_reachable_bands() {
    let zones = map(&[band(10.0, 900.0), band(-10.0, 600.0), band(30.0, 300.0)]);
    near(zones.ceiling().unwrap().stats().depth_ratio, 1.5);
    near(zones.floor().unwrap().stats().depth_ratio, 1.0);
}
