//! The persisted record of one entry candidate.
use crate::{Algorithm, Assessment};
use v2_risk_contracts::{PlanFigures, TradeSide};
use v2_runtime_core::UnixMicros;

/// Everything recorded when a candidate is decided. Plan, probability and
/// verdict fields are `None` when they could not be stated: unknown is
/// never written as zero.
#[derive(Clone, Debug, PartialEq)]
pub struct CandidateRow {
    pub at_us: UnixMicros,
    pub algorithm: Algorithm,
    pub side: TradeSide,
    pub signal_value: f64,
    pub signal_detail: String,
    pub mid: f64,
    pub spread_bps: f64,
    pub sigma_bps: f64,
    pub target_bps: f64,
    pub stop_bps: f64,
    pub quantity: Option<f64>,
    pub notional_quote: Option<f64>,
    pub margin_quote: Option<f64>,
    pub entry_liquidity: Option<String>,
    pub target_liquidity: Option<String>,
    pub stop_liquidity: Option<String>,
    pub timeout_liquidity: Option<String>,
    pub target_cost_quote: Option<f64>,
    pub stop_cost_quote: Option<f64>,
    pub timeout_cost_quote: Option<f64>,
    pub target_net_quote: Option<f64>,
    pub stop_net_quote: Option<f64>,
    pub worst_loss_quote: Option<f64>,
    pub samples: Option<i64>,
    pub p_target: Option<f64>,
    pub p_stop: Option<f64>,
    pub p_timeout: Option<f64>,
    pub expected_bps: Option<f64>,
    pub uncertainty_bps: Option<f64>,
    /// `Opened`, `Measured`, `Vetoed`, `Busy`, `Observed` or `NoPlan`.
    pub decision: &'static str,
    pub blocked_by: Option<String>,
}

impl Default for CandidateRow {
    fn default() -> Self {
        Self {
            at_us: 0,
            algorithm: Algorithm::Baseline,
            side: TradeSide::Long,
            signal_value: 0.0,
            signal_detail: String::new(),
            mid: 0.0,
            spread_bps: 0.0,
            sigma_bps: 0.0,
            target_bps: 0.0,
            stop_bps: 0.0,
            quantity: None,
            notional_quote: None,
            margin_quote: None,
            entry_liquidity: None,
            target_liquidity: None,
            stop_liquidity: None,
            timeout_liquidity: None,
            target_cost_quote: None,
            stop_cost_quote: None,
            timeout_cost_quote: None,
            target_net_quote: None,
            stop_net_quote: None,
            worst_loss_quote: None,
            samples: None,
            p_target: None,
            p_stop: None,
            p_timeout: None,
            expected_bps: None,
            uncertainty_bps: None,
            decision: "NoPlan",
            blocked_by: None,
        }
    }
}

impl CandidateRow {
    /// Copies size, leg liquidity and planned costs from the cost plan.
    pub fn with_plan(mut self, figures: &PlanFigures) -> Self {
        let text = |liquidity| Some(format!("{liquidity:?}"));
        self.quantity = Some(figures.quantity);
        self.notional_quote = Some(figures.entry_notional_quote);
        self.margin_quote = Some(figures.margin_used_quote);
        self.entry_liquidity = text(figures.legs.entry);
        self.target_liquidity = text(figures.target.exit_liquidity);
        self.stop_liquidity = text(figures.stop.exit_liquidity);
        self.timeout_liquidity = text(figures.timeout.exit_liquidity);
        self.target_cost_quote = Some(figures.target.total_cost_quote);
        self.stop_cost_quote = Some(figures.stop.total_cost_quote);
        self.timeout_cost_quote = Some(figures.timeout.cost_at_reference_quote);
        self.target_net_quote = Some(figures.target.net_quote);
        self.stop_net_quote = Some(figures.stop.net_quote);
        self.worst_loss_quote = Some(figures.worst_case_loss_quote);
        self
    }
    /// Copies the probabilities and the utility they imply.
    pub fn with_assessment(mut self, assessment: &Assessment) -> Self {
        self.samples = Some(assessment.samples as i64);
        self.p_target = Some(assessment.probabilities.target);
        self.p_stop = Some(assessment.probabilities.stop);
        self.p_timeout = Some(assessment.probabilities.timeout);
        self.expected_bps = Some(assessment.utility.expected_bps);
        self.uncertainty_bps = Some(assessment.utility.uncertainty_bps);
        self
    }
}
