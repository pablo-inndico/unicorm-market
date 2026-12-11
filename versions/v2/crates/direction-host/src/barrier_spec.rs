//! The measurement proposes barriers from its zones; it never acts.
use std::sync::Arc;

use v2_analysis_contracts::{
    AnalysisInputView, BarrierReference, BarrierSide, ForecastHorizon, PAYOFF_POLICY_VERSION,
};
use v2_entry_signals::{Direction, PriceBand, zone_map};
use v2_runtime_core::{INTERNAL_MEASUREMENT_SCHEMA_VERSION, SettingsCandidate, SettingsPort};

use crate::edge_spec::T0;
use crate::input_spec::settings;
use crate::{Call, Measurement, measurement_barrier};

fn view() -> Arc<AnalysisInputView> {
    let settings = SettingsPort::new()
        .apply(SettingsCandidate::minimal("BTCUSDT"))
        .unwrap();
    Arc::new(AnalysisInputView {
        schema_version: 1,
        measurement_schema_version: INTERNAL_MEASUREMENT_SCHEMA_VERSION,
        settings,
        assessed_at_us: T0,
        context: None,
        evidence: None,
        book: None,
    })
}

/// A measurement naming `direction` with a ceiling 20 bps above and a
/// floor 10 bps below a price of 100.
fn sided(direction: Direction) -> Measurement {
    let operation = settings("direction.mode = measure");
    let band = |low_price: f64, high_price: f64| PriceBand {
        low_price,
        high_price,
        resting_quote: 1_000.0,
        persistence: 1.0,
        traded_quote: 0.0,
        liquidated_quote: 0.0,
        ..PriceBand::default()
    };
    let bands = [band(100.2, 100.25), band(99.85, 99.9)];
    let mut record = crate::measure_spec::measured("direction.mode = measure").unwrap();
    record.zones = Some(zone_map(&bands, 100.0, T0, &operation).unwrap());
    record.call = Call::Side {
        direction,
        strength: 0.7,
    };
    record
}

#[test]
fn a_sided_measurement_proposes_the_zone_ahead_as_target_and_the_zone_behind_as_stop() {
    let near = |actual: f64, expected: f64| assert!((actual - expected).abs() < 1e-6, "{actual}");
    let view = view();
    let horizon_us = view.settings.candidate().operation_horizon_us;
    let long = measurement_barrier(&sided(Direction::Up), view.clone()).unwrap();
    let request = long.for_shadow();
    assert_eq!(request.side, BarrierSide::Long);
    near(request.target_distance_bps, 20.0);
    near(request.stop_distance_bps, 10.0);
    assert_eq!(
        (request.schema_version, request.reference),
        (1, BarrierReference::Midpoint)
    );
    assert_eq!(request.policy_version, PAYOFF_POLICY_VERSION);
    assert_eq!(
        request.horizon,
        ForecastHorizon::ElapsedTime {
            duration_us: horizon_us
        }
    );
    assert!(Arc::ptr_eq(&request.input, &view));
    // The zone map lives 30 s, well inside the operation horizon.
    assert_eq!(request.expires_at_us, T0 + 30_000_000);

    let short = measurement_barrier(&sided(Direction::Down), view).unwrap();
    assert_eq!(short.for_shadow().side, BarrierSide::Short);
    near(short.for_shadow().target_distance_bps, 10.0);
    near(short.for_shadow().stop_distance_bps, 20.0);
}

#[test]
fn no_side_or_a_missing_zone_proposes_nothing() {
    let unsided = crate::measure_spec::measured("direction.mode = measure").unwrap();
    assert!(measurement_barrier(&unsided, view()).is_none());
    // The real book of the fixture has a ceiling and no floor.
    let mut one_zone = sided(Direction::Up);
    one_zone.zones = unsided.zones;
    assert!(measurement_barrier(&one_zone, view()).is_none());
    let mut blind = sided(Direction::Up);
    blind.zones = None;
    assert!(measurement_barrier(&blind, view()).is_none());
}
