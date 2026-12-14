#![cfg(test)]
use crate::{EmpiricalUtility, assess};
use v2_entry_signals::FirstPassageEstimate;
use v2_execution_economics::compute_figures;
use v2_risk_contracts::{DepthImpact, ImpactQuery, ImpactSource};
use v2_risk_simulation::{UtilitySource, reference_terms};

struct NoImpact;
impl ImpactSource for NoImpact {
    fn taker_impact(&self, _query: ImpactQuery) -> DepthImpact {
        DepthImpact::Available { quote: 0.0 }
    }
}

fn estimate(target: f64, stop: f64, mean: f64, variance: f64) -> FirstPassageEstimate {
    FirstPassageEstimate {
        target,
        stop,
        timeout: 1.0 - target - stop,
        mean_timeout_return_bps: mean,
        timeout_return_variance: variance,
        samples: 100,
    }
}

#[test]
fn utility_is_the_probability_weighted_net_result_of_the_three_routes() {
    let figures = compute_figures(&reference_terms(), &NoImpact).unwrap();
    let notional = figures.entry_notional_quote;
    let bps = |quote: f64| quote / notional * 10_000.0;
    let (target, stop) = (bps(figures.target.net_quote), bps(figures.stop.net_quote));
    let timeout = 2.0 - bps(figures.timeout.cost_at_reference_quote);
    let e = estimate(0.5, 0.3, 2.0, 16.0);
    let assessment = assess(&figures, &e).unwrap();
    let expected = 0.5 * target + 0.3 * stop + 0.2 * timeout;
    assert!((assessment.utility.expected_bps - expected).abs() < 1e-9);
    // Standard error of the mean outcome over the 100 samples.
    let second = 0.5 * target * target + 0.3 * stop * stop + 0.2 * (timeout * timeout + 16.0);
    let error = ((second - expected * expected) / 100.0).sqrt();
    assert!((assessment.utility.uncertainty_bps - error).abs() < 1e-9);
    assert_eq!(assessment.samples, 100);
    assert_eq!(assessment.probabilities.target, 0.5);
}

#[test]
fn the_source_states_no_utility_without_an_estimate() {
    let figures = compute_figures(&reference_terms(), &NoImpact).unwrap();
    assert_eq!(EmpiricalUtility(None).net_utility(&figures), None);
    let source = EmpiricalUtility(Some(estimate(0.5, 0.3, 0.0, 0.0)));
    assert!(source.net_utility(&figures).is_some());
}

#[test]
fn invalid_probabilities_state_no_utility() {
    let figures = compute_figures(&reference_terms(), &NoImpact).unwrap();
    let mut broken = estimate(0.7, 0.6, 0.0, 0.0);
    broken.timeout = 0.1;
    assert!(assess(&figures, &broken).is_none());
}
