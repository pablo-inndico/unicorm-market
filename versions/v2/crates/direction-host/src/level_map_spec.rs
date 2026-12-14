use v2_entry_signals::PriceBand;
use v2_operation_settings::LevelMapSettings;

use super::LevelMap;

fn band(low: f64, absorbed: f64, held: u32, broken: u32, pulled: f64, traded: f64) -> PriceBand {
    PriceBand {
        low_price: low,
        high_price: low + 1.0,
        absorbed_quote: absorbed,
        held,
        broken,
        pulled_quote: pulled,
        traded_quote: traded,
        ..PriceBand::default()
    }
}

#[test]
fn the_nearest_significant_floor_and_ceiling_with_their_strength() {
    let bands = [
        band(90.0, 5_000.0, 6, 0, 0.0, 1_000.0),
        // Near but insignificant: skipped.
        band(98.0, 10.0, 1, 0, 0.0, 10.0),
        band(96.0, 4_000.0, 2, 2, 0.0, 1_000.0),
        band(103.0, 6_000.0, 0, 0, 3_000.0, 1_000.0),
        band(110.0, 100.0, 0, 0, 0.0, 0.0),
    ];
    let keys = LevelMapSettings {
        significant_quantile: 0.5,
        ..LevelMapSettings::default()
    };
    let map = LevelMap::of(&bands, 100.0, &keys);
    let floor = map.floor.expect("floor");
    // Band 96-97: 300 bps below, held 2 broke 2.
    assert!((floor.distance_bps - (100.0f64 / 97.0).ln() * 10_000.0).abs() < 1e-9);
    assert!((floor.hold - 0.5).abs() < 1e-12);
    let ceiling = map.ceiling.expect("ceiling");
    // Band 103: three quarters of what touched it was pulled.
    assert!((ceiling.pulled_share - 0.75).abs() < 1e-12);
    assert!((ceiling.strength - 0.5 * 0.5 * 0.25).abs() < 1e-12);
    assert!(map.channel_width_bps().is_some());
}

#[test]
fn nothing_absorbed_is_no_map() {
    let map = LevelMap::of(
        &[band(90.0, 0.0, 0, 0, 0.0, 0.0)],
        100.0,
        &LevelMapSettings::default(),
    );
    assert_eq!(map, LevelMap::default());
}
