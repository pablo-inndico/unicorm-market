#![cfg(test)]
use crate::{RemainingOutlook, RemainingTerms, UtilityError, remaining_utility};

fn terms() -> RemainingTerms {
    RemainingTerms {
        current_return_bps: 10.0,
        target_return_bps: 60.0,
        stop_return_bps: -40.0,
        target_cost_bps: 2.0,
        stop_cost_bps: 6.0,
        timeout_cost_bps: 5.0,
        exit_now_cost_bps: 5.0,
        remaining_sigma_bps: 20.0,
        risk_aversion: 0.0,
    }
}

fn outlook(target: f64, stop: f64, timeout_return_bps: f64) -> RemainingOutlook {
    RemainingOutlook {
        target,
        stop,
        timeout: 1.0 - target - stop,
        timeout_return_bps,
        samples: 100.0,
    }
}

#[test]
fn the_advantage_is_the_value_of_staying_minus_the_value_of_leaving_now() {
    let utility = remaining_utility(&terms(), &outlook(0.3, 0.2, 12.0)).unwrap();
    // 0.3 x (60 - 2) + 0.2 x (-40 - 6) + 0.5 x (12 - 5) = 11.7; leaving: 10 - 5.
    assert!((utility.continue_bps - 11.7).abs() < 1e-9);
    assert!((utility.exit_now_bps - 5.0).abs() < 1e-9);
    assert!((utility.advantage_bps - 6.7).abs() < 1e-9);
    // Outcome variance 0.3 x 58^2 + 0.2 x 46^2 + 0.5 x 7^2 - 11.7^2 over 100.
    let variance: f64 = 0.3 * 58.0 * 58.0 + 0.2 * 46.0 * 46.0 + 0.5 * 49.0 - 11.7 * 11.7;
    assert!((utility.error_bps - (variance / 100.0).sqrt()).abs() < 1e-9);
}

#[test]
fn the_exit_cost_counts_only_as_the_difference_between_now_and_later() {
    // No drift and every route as dear as leaving now: nothing to gain or
    // lose by waiting, whatever the cost level is.
    let neutral = |cost: f64| {
        let mut t = terms();
        (t.target_cost_bps, t.stop_cost_bps) = (cost, cost);
        (t.timeout_cost_bps, t.exit_now_cost_bps) = (cost, cost);
        // 0.25 x 60 + 0.25 x -40 + 0.5 x 10 = 10 = current return.
        remaining_utility(&t, &outlook(0.25, 0.25, 10.0)).unwrap()
    };
    assert!(neutral(5.0).advantage_bps.abs() < 1e-9);
    assert!(neutral(50.0).advantage_bps.abs() < 1e-9);
}

#[test]
fn remaining_risk_is_charged_to_staying() {
    let mut priced = terms();
    priced.risk_aversion = 0.1;
    let free = remaining_utility(&terms(), &outlook(0.25, 0.25, 10.0)).unwrap();
    let charged = remaining_utility(&priced, &outlook(0.25, 0.25, 10.0)).unwrap();
    assert!((free.advantage_bps - charged.advantage_bps - 2.0).abs() < 1e-9);
}

#[test]
fn an_outlook_without_observations_has_no_bounded_error() {
    let mut blind = outlook(0.3, 0.2, 12.0);
    blind.samples = 0.0;
    let utility = remaining_utility(&terms(), &blind).unwrap();
    assert!(utility.error_bps.is_infinite());
}

#[test]
fn invalid_probabilities_and_non_finite_terms_are_refused() {
    let invalid = Err(UtilityError::InvalidProbabilities);
    let mut skewed = outlook(0.6, 0.6, 0.0);
    skewed.timeout = 0.0;
    assert_eq!(remaining_utility(&terms(), &skewed), invalid);
    assert_eq!(
        remaining_utility(&terms(), &outlook(-0.1, 0.2, 0.0)),
        invalid
    );
    let mut broken = terms();
    broken.exit_now_cost_bps = f64::NAN;
    let refused = remaining_utility(&broken, &outlook(0.3, 0.2, 0.0));
    assert_eq!(refused, Err(UtilityError::NonFinite));
}
