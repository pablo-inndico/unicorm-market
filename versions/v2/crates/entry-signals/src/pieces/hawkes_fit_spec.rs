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

#[test]
fn a_window_that_cannot_be_is_refused_with_its_reason() {
    let times = series(1, 0.5, 0.6, 2.0, 2_000.0);
    let mut unordered = times.clone();
    unordered.swap(10, 400);
    assert_eq!(fit(unordered, 2_000), Err(FitError::InvalidWindow));
    assert_eq!(fit(times.clone(), 1_000), Err(FitError::InvalidWindow));
    let late = EventWindow {
        start_us: 5_000_000,
        end_us: 2_000_000_000,
        times_us: times.clone(),
    };
    let keys = HawkesPieceSettings::default();
    assert_eq!(fit_hawkes(&late, &keys), Err(FitError::InvalidWindow));
    let empty = EventWindow {
        start_us: 7,
        end_us: 7,
        times_us: times,
    };
    assert_eq!(fit_hawkes(&empty, &keys), Err(FitError::InvalidWindow));
}

#[test]
fn a_poisson_series_shows_almost_no_excitation() {
    // Stated tolerance: a series without memory fits a branching below 0.1.
    for seed in [1, 2, 3] {
        let fitted = fit(series(seed, 1.0, 0.0, 2.0, 2_000.0), 2_000).unwrap();
        assert!(fitted.branching < 0.1, "{fitted:?}");
        assert!((fitted.baseline_per_s - 1.0).abs() < 0.2, "{fitted:?}");
    }
}

#[test]
fn the_branching_ratio_never_passes_the_stationarity_bound_and_the_fit_is_deterministic() {
    let keys = HawkesPieceSettings {
        max_branching: 0.5,
        ..HawkesPieceSettings::default()
    };
    let series = window(series(2, 0.5, 0.6, 2.0, 2_000.0), 2_000);
    let capped = fit_hawkes(&series, &keys).unwrap();
    assert!(capped.branching <= 0.5, "{capped:?}");
    assert_eq!(fit_hawkes(&series, &keys), Ok(capped));
}
