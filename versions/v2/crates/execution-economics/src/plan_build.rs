//! Atomic construction of `CandidateCostPlan` from its identified owners.
use crate::{PlanTerms, compute_figures};
use std::sync::Arc;
use v2_analysis_contracts::BarrierSide;
use v2_risk_contracts::{
    CandidateCostPlan, CostPlanRequest, FundingView, PlanBuildError, TradeSide,
};

/// Builds the complete plan or returns a typed reason. Reads only the request.
///
/// The notional comes from the session capital, exposure fraction and leverage
/// of the SAME `Arc` of Settings the intent retains; there is no default
/// capital. The spread is the one of the origin publication the intent
/// references; it is not recomputed.
pub fn build_cost_plan(
    request: &CostPlanRequest<'_>,
) -> Result<Arc<CandidateCostPlan>, PlanBuildError> {
    let intent = &request.intent;
    if !Arc::ptr_eq(&request.settings, intent.settings()) {
        return Err(PlanBuildError::ForeignSettings);
    }
    if std::mem::size_of::<CandidateCostPlan>() > request.available_bytes {
        return Err(PlanBuildError::CapacityExceeded);
    }
    if request.now_us > intent.expires_at_us() || request.now_us >= intent.deadline_at_us() {
        return Err(PlanBuildError::InvalidIntent);
    }
    let crossed_funding_rate = match request.funding {
        FundingView::Unknown => return Err(PlanBuildError::FundingUnavailable),
        FundingView::NextMark { at_us, rate }
            if at_us > intent.origin_at_us() && at_us <= intent.deadline_at_us() =>
        {
            Some(rate.ok_or(PlanBuildError::FundingUnavailable)?)
        }
        FundingView::NextMark { .. } => None,
    };
    let barrier = intent.request();
    let origin = barrier
        .input
        .context
        .as_ref()
        .ok_or(PlanBuildError::InvalidIntent)?;
    let candidate = request.settings.candidate();
    let terms = PlanTerms {
        capital_quote: candidate.starting_capital_quote,
        exposure_fraction: candidate.max_exposure_fraction,
        leverage: candidate.leverage,
        max_notional_quote: candidate.max_notional_quote,
        loss_fraction: candidate.per_trade_loss_fraction,
        side: match barrier.side {
            BarrierSide::Long => TradeSide::Long,
            BarrierSide::Short => TradeSide::Short,
        },
        origin_midpoint: intent.origin_midpoint(),
        target_distance_bps: barrier.target_distance_bps,
        stop_distance_bps: barrier.stop_distance_bps,
        size_scale: request.size_scale,
        fees: request.fees,
        legs: request.legs,
        limits: request.limits,
        filters: request.filters,
        origin_spread_bps: origin.snapshot.fast.spread_bps,
        crossed_funding_rate,
    };
    let figures = compute_figures(&terms, request.impact)?;
    CandidateCostPlan::seal(
        request.settings.clone(),
        intent.clone(),
        figures,
        request.now_us,
    )
}
