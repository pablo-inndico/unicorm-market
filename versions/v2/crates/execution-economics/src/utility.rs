//! Expected net utility of a candidate (R2). Economics computes; Risk vetoes.
use v2_risk_contracts::PlanFigures;
use v2_runtime_core::{BasisPoints, QuoteAmount, Ratio};

/// Calibrated first-passage probabilities. They come from V2-6, never from
/// terminal quantiles.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FirstPassage {
    pub target: Ratio,
    pub stop: Ratio,
    pub timeout: Ratio,
}

/// Why the utility cannot be stated.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum UtilityError {
    InvalidProbabilities,
    NonFinite,
}

const PROBABILITY_TOLERANCE: f64 = 1e-9;

/// `EU = p_T x net_T + p_S x net_S + p_O x (E[gross | timeout] - timeout cost)`,
/// in basis points of the entry notional. Uncertainty is NOT discounted here:
/// Risk discounts it once, in the `net_utility` rule.
pub fn expected_net_utility_bps(
    figures: &PlanFigures,
    probabilities: FirstPassage,
    expected_timeout_gross_quote: QuoteAmount,
) -> Result<BasisPoints, UtilityError> {
    let p = probabilities;
    let each_valid = [p.target, p.stop, p.timeout]
        .iter()
        .all(|v| v.is_finite() && (0.0..=1.0).contains(v));
    if !each_valid || (p.target + p.stop + p.timeout - 1.0).abs() > PROBABILITY_TOLERANCE {
        return Err(UtilityError::InvalidProbabilities);
    }
    let timeout_net = expected_timeout_gross_quote - figures.timeout.cost_at_reference_quote;
    let utility_quote = p.target * figures.target.net_quote
        + p.stop * figures.stop.net_quote
        + p.timeout * timeout_net;
    let utility_bps = utility_quote / figures.entry_notional_quote * 10_000.0;
    if !utility_bps.is_finite() {
        return Err(UtilityError::NonFinite);
    }
    Ok(utility_bps)
}
