//! `CandidateCostPlan`: one immutable cost fact per entry candidate.
use crate::{FeeSchedule, FundingReason, LegLiquidity, LegPolicy, PlanBuildError, TradeSide};
use std::sync::Arc;
use v2_analysis_contracts::{BarrierIntent, SourceWatermark};
use v2_runtime_core::{
    BaseQuantity, BasisPoints, LeverageMultiple, PriceQuotePerBase, QuoteAmount,
    SharedSettingsSnapshot, UnixMicros,
};

/// Complete cost of one barrier route. Each component is counted once.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RouteCost {
    pub exit_liquidity: LegLiquidity,
    pub exit_price: PriceQuotePerBase,
    pub exit_notional_quote: QuoteAmount,
    pub entry_fee_quote: QuoteAmount,
    pub exit_fee_quote: QuoteAmount,
    /// Half spread of every taker leg of the route (entry and exit).
    pub half_spread_quote: QuoteAmount,
    /// Depth impact of every taker leg of the route (entry and exit).
    pub impact_quote: QuoteAmount,
    /// Signed funding paid (positive) or received (negative).
    pub funding_quote: QuoteAmount,
    pub total_cost_quote: QuoteAmount,
    pub total_cost_bps: BasisPoints,
    pub gross_quote: QuoteAmount,
    pub net_quote: QuoteAmount,
    pub net_bps: BasisPoints,
}

/// Timeout route: the exit price is unknown, so gross is not a plan field.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TimeoutRouteCost {
    pub exit_liquidity: LegLiquidity,
    /// Cost when the exit happens at the origin midpoint.
    pub cost_at_reference_quote: QuoteAmount,
    pub cost_at_stop_quote: QuoteAmount,
    pub cost_at_target_quote: QuoteAmount,
    pub cost_at_reference_bps: BasisPoints,
}

/// Every number of the plan. Produced once by the builder, never recomputed.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlanFigures {
    pub side: TradeSide,
    pub origin_midpoint: PriceQuotePerBase,
    pub origin_spread_bps: BasisPoints,
    pub quantity: BaseQuantity,
    pub entry_notional_quote: QuoteAmount,
    pub margin_used_quote: QuoteAmount,
    pub effective_leverage: LeverageMultiple,
    pub target: RouteCost,
    pub stop: RouteCost,
    pub timeout: TimeoutRouteCost,
    pub worst_case_loss_quote: QuoteAmount,
    pub loss_budget_quote: QuoteAmount,
    pub fees: FeeSchedule,
    pub legs: LegPolicy,
    pub funding_reason: FundingReason,
    /// Maker adverse selection is measured by V2-8; until then it is not zero.
    pub adverse_selection_measured: bool,
}

/// Typed reason a built plan can no longer be used.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PlanValidationError {
    ForeignSettings,
    ForeignIntent,
    Expired,
    OriginChanged,
    TimeBeforeConstruction,
}

/// Immutable plan shared by `Arc`. Risk, Decision, Shadow and audit retain the
/// same object; identity is by pointer, never by equal values.
#[derive(Debug)]
pub struct CandidateCostPlan {
    settings: SharedSettingsSnapshot,
    intent: Arc<BarrierIntent>,
    figures: PlanFigures,
    built_at_us: UnixMicros,
    expires_at_us: UnixMicros,
    deadline_at_us: UnixMicros,
    requested_bytes: usize,
}

impl CandidateCostPlan {
    /// Seals complete figures. Rejects any plan that breaks a contract invariant.
    pub fn seal(
        settings: SharedSettingsSnapshot,
        intent: Arc<BarrierIntent>,
        figures: PlanFigures,
        built_at_us: UnixMicros,
    ) -> Result<Arc<Self>, PlanBuildError> {
        if !Arc::ptr_eq(&settings, intent.settings()) {
            return Err(PlanBuildError::ForeignSettings);
        }
        if built_at_us > intent.expires_at_us() || built_at_us >= intent.deadline_at_us() {
            return Err(PlanBuildError::InvalidIntent);
        }
        if !figures.worst_case_loss_quote.is_finite() || !figures.loss_budget_quote.is_finite() {
            return Err(PlanBuildError::NonFinite);
        }
        if figures.worst_case_loss_quote > figures.loss_budget_quote {
            return Err(PlanBuildError::LossBudgetExceeded);
        }
        Ok(Arc::new(Self {
            expires_at_us: intent.expires_at_us().min(intent.deadline_at_us()),
            deadline_at_us: intent.deadline_at_us(),
            settings,
            intent,
            figures,
            built_at_us,
            requested_bytes: std::mem::size_of::<Self>(),
        }))
    }

    /// Requalifies the plan for a consumer. Never renews expiry, never mutates.
    pub fn validate(
        &self,
        settings: &SharedSettingsSnapshot,
        intent: &Arc<BarrierIntent>,
        current_origin: &SourceWatermark,
        now_us: UnixMicros,
    ) -> Result<(), PlanValidationError> {
        if !Arc::ptr_eq(&self.settings, settings) {
            return Err(PlanValidationError::ForeignSettings);
        }
        if !Arc::ptr_eq(&self.intent, intent) {
            return Err(PlanValidationError::ForeignIntent);
        }
        if now_us < self.built_at_us {
            return Err(PlanValidationError::TimeBeforeConstruction);
        }
        if now_us > self.expires_at_us || now_us >= self.deadline_at_us {
            return Err(PlanValidationError::Expired);
        }
        let origin = &self.intent.reference_source().current;
        if origin.generation != current_origin.generation
            || origin.sequence != current_origin.sequence
        {
            return Err(PlanValidationError::OriginChanged);
        }
        Ok(())
    }

    pub fn settings(&self) -> &SharedSettingsSnapshot {
        &self.settings
    }
    pub fn intent(&self) -> &Arc<BarrierIntent> {
        &self.intent
    }
    pub fn figures(&self) -> &PlanFigures {
        &self.figures
    }
    pub fn worst_case_loss_quote(&self) -> QuoteAmount {
        self.figures.worst_case_loss_quote
    }
    pub fn loss_budget_quote(&self) -> QuoteAmount {
        self.figures.loss_budget_quote
    }
    /// Budget left after the planned worst case.
    pub fn loss_slack_quote(&self) -> QuoteAmount {
        self.figures.loss_budget_quote - self.figures.worst_case_loss_quote
    }
    pub fn built_at_us(&self) -> UnixMicros {
        self.built_at_us
    }
    pub fn origin_at_us(&self) -> UnixMicros {
        self.intent.origin_at_us()
    }
    pub fn expires_at_us(&self) -> UnixMicros {
        self.expires_at_us
    }
    pub fn deadline_at_us(&self) -> UnixMicros {
        self.deadline_at_us
    }
    pub fn policy_version(&self) -> &'static str {
        crate::COST_PLAN_POLICY_VERSION
    }
    pub fn schema_version(&self) -> u16 {
        crate::RISK_CONTRACT_SCHEMA_VERSION
    }
    pub fn requested_bytes(&self) -> usize {
        self.requested_bytes
    }
}
