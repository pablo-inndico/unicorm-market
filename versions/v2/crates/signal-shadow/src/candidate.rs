//! The persisted record of one entry candidate.
use crate::{Algorithm, Assessment};
use v2_entry_signals::{ContextBucket, MarketContext};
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
    /// `Opened`, `Measured`, `Vetoed`, `Warming`, `Busy`, `Observed` or
    /// `NoPlan`.
    pub decision: &'static str,
    pub blocked_by: Option<String>,
    /// Position of the mid in the 1 h, 4 h and 24 h range, 0 low to 1 high.
    pub range_position_1h: Option<f64>,
    pub range_position_4h: Option<f64>,
    pub range_position_24h: Option<f64>,
    pub to_high_1h_bps: Option<f64>,
    pub to_low_1h_bps: Option<f64>,
    pub vwap_deviation_bps: Option<f64>,
    pub trend_z_1h: Option<f64>,
    pub trend_efficiency_1h: Option<f64>,
    pub utc_hour: u8,
    /// `ContextBucket` name of the candidate in its own direction.
    pub context_bucket: &'static str,
    /// `bucket` or `pooled`: which sample the probabilities came from.
    pub probability_basis: Option<&'static str>,
    /// Expected net utility of the control for the same side and context.
    /// Range-based forecast of the horizon volatility, recorded next to
    /// the realized-volatility `sigma_bps` that scaled the barriers.
    pub sigma_forecast_bps: Option<f64>,
    pub control_expected_bps: Option<f64>,
    /// Candidate utility minus the control's, and its standard error.
    pub advantage_bps: Option<f64>,
    pub advantage_uncertainty_bps: Option<f64>,
    /// Revision of the operation settings the decision was taken with.
    pub settings_revision: u64,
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
            range_position_1h: None,
            range_position_4h: None,
            range_position_24h: None,
            to_high_1h_bps: None,
            to_low_1h_bps: None,
            vwap_deviation_bps: None,
            trend_z_1h: None,
            trend_efficiency_1h: None,
            utc_hour: 0,
            context_bucket: ContextBucket::Unknown.name(),
            probability_basis: None,
            sigma_forecast_bps: None,
            control_expected_bps: None,
            advantage_bps: None,
            advantage_uncertainty_bps: None,
            settings_revision: 0,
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
    /// Copies the market context and the candidate's bucket in it.
    pub fn with_context(mut self, context: &MarketContext, bucket: ContextBucket) -> Self {
        self.range_position_1h = context.range_1h.map(|range| range.position);
        self.range_position_4h = context.range_4h.map(|range| range.position);
        self.range_position_24h = context.range_24h.map(|range| range.position);
        self.to_high_1h_bps = context.range_1h.map(|range| range.to_high_bps);
        self.to_low_1h_bps = context.range_1h.map(|range| range.to_low_bps);
        self.vwap_deviation_bps = context.vwap_deviation_bps;
        self.trend_z_1h = context.trend_1h.map(|trend| trend.z);
        self.trend_efficiency_1h = context.trend_1h.map(|trend| trend.efficiency);
        self.utc_hour = context.utc_hour;
        self.context_bucket = bucket.name();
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
