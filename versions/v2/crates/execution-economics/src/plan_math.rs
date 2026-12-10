//! Sizing of the candidate cost plan. Route arithmetic lives in `routes`.
use crate::routes;
use v2_risk_contracts::{
    FeeSchedule, ImpactSource, InstrumentFilters, LegPolicy, OperatorLimits, PlanBuildError,
    PlanFigures, TradeSide,
};
use v2_runtime_core::{
    BasisPoints, Fraction, LeverageMultiple, PriceQuotePerBase, QuoteAmount, Ratio,
};

const STEP_EPSILON: f64 = 1e-9;
const MAX_FIT_STEPS: usize = 64;

/// Plain numeric inputs of the plan, already read from their owners.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlanTerms {
    pub capital_quote: QuoteAmount,
    pub exposure_fraction: Fraction,
    pub leverage: LeverageMultiple,
    pub max_notional_quote: QuoteAmount,
    pub loss_fraction: Fraction,
    pub side: TradeSide,
    pub origin_midpoint: PriceQuotePerBase,
    pub target_distance_bps: BasisPoints,
    pub stop_distance_bps: BasisPoints,
    pub size_scale: Fraction,
    pub fees: FeeSchedule,
    pub legs: LegPolicy,
    pub limits: OperatorLimits,
    pub filters: Option<InstrumentFilters>,
    pub origin_spread_bps: Option<BasisPoints>,
    /// `Some` only when the interval crosses a funding mark.
    pub crossed_funding_rate: Option<Ratio>,
}

/// Computes the complete figures or a typed reason. Never a partial result.
///
/// Sizing (doc 03, section 4): `M = C x f_e`, `B = min(C x f_l, cap x M)`,
/// `N* = min(M x L, N_max, B / l_S) x k`, `q = floor(N* / m, step)`.
/// The quantity is stepped down until the planned worst case fits the budget.
pub fn compute_figures(
    terms: &PlanTerms,
    impact: &dyn ImpactSource,
) -> Result<PlanFigures, PlanBuildError> {
    let t = terms;
    let positive = |v: f64| v.is_finite() && v > 0.0;
    if !positive(t.capital_quote) {
        return Err(PlanBuildError::MissingCapital);
    }
    if !t.fees.is_valid() {
        return Err(PlanBuildError::MissingFeeSchedule);
    }
    let finite_inputs = [
        t.origin_midpoint,
        t.exposure_fraction,
        t.leverage,
        t.max_notional_quote,
    ]
    .into_iter()
    .all(positive)
        && t.loss_fraction.is_finite()
        && t.loss_fraction >= 0.0
        && t.crossed_funding_rate.is_none_or(f64::is_finite);
    if !finite_inputs {
        return Err(PlanBuildError::NonFinite);
    }
    let distance = |v: f64| positive(v) && v < 10_000.0;
    if !distance(t.target_distance_bps) || !distance(t.stop_distance_bps) {
        return Err(PlanBuildError::InvalidIntent);
    }
    if !positive(t.size_scale) || t.size_scale > 1.0 {
        return Err(PlanBuildError::InvalidSizeScale);
    }
    if t.leverage > t.limits.max_leverage {
        return Err(PlanBuildError::LeverageAboveCap);
    }
    let margin = t.capital_quote * t.exposure_fraction;
    if margin < t.limits.min_margin_quote || margin > t.limits.max_margin_quote {
        return Err(PlanBuildError::MarginOutOfRange);
    }
    let filters = t
        .filters
        .ok_or(PlanBuildError::InstrumentFiltersUnavailable)?;
    let spread = t
        .origin_spread_bps
        .ok_or(PlanBuildError::SpreadUnavailable)?;
    if !spread.is_finite() || spread < 0.0 || !positive(filters.quantity_step) {
        return Err(PlanBuildError::NonFinite);
    }
    let budget = (t.capital_quote * t.loss_fraction).min(t.limits.margin_loss_fraction * margin);
    let prices = routes::Prices::new(t);
    let stop_loss_fraction = routes::stop_loss_fraction(t, spread, &prices);
    let loss_bound = if stop_loss_fraction > 0.0 {
        budget / stop_loss_fraction
    } else {
        f64::INFINITY
    };
    let notional = (margin * t.leverage)
        .min(t.max_notional_quote)
        .min(loss_bound)
        * t.size_scale;
    let mut steps = (notional / t.origin_midpoint / filters.quantity_step + STEP_EPSILON).floor();
    for _ in 0..MAX_FIT_STEPS {
        let quantity = steps * filters.quantity_step;
        if quantity < filters.min_quantity
            || quantity * t.origin_midpoint < filters.min_notional_quote
        {
            return Err(PlanBuildError::BelowVenueMinimum);
        }
        let figures = routes::figures(t, spread, &prices, quantity, budget, impact)?;
        if figures.worst_case_loss_quote <= budget {
            return Ok(figures);
        }
        steps -= 1.0;
    }
    Err(PlanBuildError::LossBudgetExceeded)
}
