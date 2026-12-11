//! Directional pieces: each one freezes a measurement and votes through the
//! same rule. A piece never weighs itself against another.
mod depth_change;
mod engine;
#[cfg(test)]
mod invariants;
mod measure;
mod rolling;
mod units;

mod best_imbalance;
mod depth_imbalance;
mod liquidation_imbalance;
mod multi_level_ofi;
mod ofi;
mod queue_depletion;
mod spot_perp_basis;
mod sweep;
mod top_account_change;
mod top_position_change;
mod trade_count_imbalance;
mod trade_imbalance;
mod trend;
mod vwap_deviation;

mod absorption;
mod composite_v1;
mod cvd;
mod depth_delta_pressure;
mod flow_efficiency;
mod flow_persistence;
mod forced_flow;
mod hawkes;
mod hawkes_fit;
#[path = "hawkes_fit_spec.rs"]
mod hawkes_fit_spec;
mod hawkes_sim;
mod hurst;
mod kalman_trend;
mod liquidity_persistence;
mod liquidity_sensitivity;
mod oi_delta_regime;
mod shock;

pub use best_imbalance::best_imbalance_piece;
pub use depth_imbalance::depth_imbalance_piece;
pub use engine::{DirectionPiece, Frozen, Measured, PieceIdentity};
pub use liquidation_imbalance::{LiquidatedNotional, liquidation_imbalance_piece};
pub use multi_level_ofi::{BookFlow, multi_level_ofi_piece};
pub use ofi::ofi_piece;
pub use queue_depletion::queue_depletion_piece;
pub use spot_perp_basis::spot_perp_basis_piece;
pub use sweep::sweep_piece;
pub use top_account_change::top_account_change_piece;
pub use top_position_change::top_position_change_piece;
pub use trade_count_imbalance::trade_count_imbalance_piece;
pub use trade_imbalance::trade_imbalance_piece;
pub use trend::trend_piece;
pub use vwap_deviation::vwap_deviation_piece;

pub use absorption::{AbsorptionWindow, absorption_piece};
pub use composite_v1::{SourceVote, composite_v1_piece};
pub use cvd::{MinuteDelta, cvd_piece};
pub use depth_change::DepthChange;
pub use depth_delta_pressure::depth_delta_pressure_piece;
pub use flow_efficiency::{FlowMove, flow_efficiency_piece};
pub use flow_persistence::{FlowSample, flow_persistence_piece};
pub use forced_flow::{LiquidationOrder, forced_flow_piece};
pub use hawkes::{AggressorWindows, hawkes_piece};
pub use hawkes_fit::{EventWindow, FitError, HawkesFit, fit_hawkes};
pub use hurst::{hurst_exponent, hurst_piece};
pub use kalman_trend::{KalmanTrend, kalman_trend_piece};
pub use liquidity_persistence::liquidity_persistence_piece;
pub use liquidity_sensitivity::{SensitivityWindow, liquidity_sensitivity_piece};
pub use oi_delta_regime::{OiMove, OiRegime, oi_delta_regime_piece, oi_regime};
pub use rolling::Rolling;
pub use shock::{ShockReading, shock_piece};
pub(crate) use units::change_bps;
pub use units::{micros_from_millis, seconds_from_micros};
