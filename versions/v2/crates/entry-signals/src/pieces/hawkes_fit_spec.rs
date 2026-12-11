#![cfg(test)]
//! The fit is checked against series generated with known parameters.
use v2_operation_settings::HawkesPieceSettings;

use super::hawkes_fit::{EventWindow, FitError, HawkesFit, fit_hawkes};
use super::hawkes_sim::series;

pub(crate) fn window(times_us: Vec<u64>, seconds: u64) -> EventWindow {
    EventWindow {
        start_us: 0,
        end_us: seconds * 1_000_000,
        times_us,
    }
}

fn fit(times_us: Vec<u64>, seconds: u64) -> Result<HawkesFit, FitError> {
    fit_hawkes(&window(times_us, seconds), &HawkesPieceSettings::default())
}

#[test]
fn it_recovers_the_parameters_a_series_was_generated_with() {
    // Stated tolerance over about 2,000 events: branching within 0.1,
    // baseline within 20 percent, decay within 25 percent.
    for seed in [1, 2, 3] {
        let fitted = fit(series(seed, 0.5, 0.6, 2.0, 2_000.0), 2_000).unwrap();
        assert!((fitted.branching - 0.6).abs() < 0.1, "{fitted:?}");
        assert!(
            (fitted.baseline_per_s / 0.5 - 1.0).abs() < 0.2,
            "{fitted:?}"
        );
        assert!((fitted.decay_per_s / 2.0 - 1.0).abs() < 0.25, "{fitted:?}");
    }
}

#[test]
fn fewer_events_than_the_stated_minimum_are_not_fitted() {
    let few: Vec<u64> = series(1, 0.5, 0.6, 2.0, 2_000.0)
        .into_iter()
        .take(199)
        .collect();
    assert_eq!(fit(few, 2_000), Err(FitError::TooFewEvents));
}
