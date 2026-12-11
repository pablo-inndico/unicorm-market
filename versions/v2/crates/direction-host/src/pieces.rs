//! Every directional piece the host can feed, built from one frozen
//! decision input. Building is pure: the same input and settings give
//! the same pieces.
//!
//! Left out on purpose: `top_account_change` and `top_position_change`
//! (their readings live in the observation pipeline and do not reach the
//! post-accept evidence seam), `composite_v1` (it re-weights other votes
//! instead of measuring the market) and the unsigned gauges (they have no
//! side and never vote).
use v2_entry_signals::EvidenceError;
use v2_entry_signals::pieces::{self, DirectionPiece};
use v2_operation_settings::OperationSnapshot;

use crate::input::DecisionInput;
use crate::rungs::rungs;

/// A piece under its name, or the reason it could not be built.
pub(crate) type Built = (&'static str, Result<DirectionPiece, EvidenceError>);

/// The pieces of `input` under `settings`: those read from the accepted
/// evidence snapshot, those read from the rolling state at their own
/// horizon, and the six window-parametrised ones once per slow rung.
pub(crate) fn build(input: &DecisionInput, settings: &OperationSnapshot) -> Vec<Built> {
    let read = input.readings();
    let mut built: Vec<Built> = vec![
        (
            "trade_imbalance",
            pieces::trade_imbalance_piece(input.trade_imbalance, settings),
        ),
        (
            "trade_count_imbalance",
            pieces::trade_count_imbalance_piece(input.trade_count_imbalance, settings),
        ),
        (
            "multi_level_ofi",
            pieces::multi_level_ofi_piece(input.book_flow, settings),
        ),
        (
            "liquidation_imbalance",
            pieces::liquidation_imbalance_piece(input.liquidated, settings),
        ),
        (
            "spot_perp_basis",
            pieces::spot_perp_basis_piece(input.basis_bps, settings),
        ),
        ("ofi", pieces::ofi_piece(read.ofi, settings)),
        (
            "queue_depletion",
            pieces::queue_depletion_piece(read.depletion, settings),
        ),
        (
            "best_imbalance",
            pieces::best_imbalance_piece(read.depletion, settings),
        ),
        ("sweep", pieces::sweep_piece(read.sweep, settings)),
        (
            "depth_imbalance",
            pieces::depth_imbalance_piece(read.depth_imbalance, settings),
        ),
        (
            "flow_efficiency",
            pieces::flow_efficiency_piece(read.flow_move, settings),
        ),
        (
            "absorption",
            pieces::absorption_piece(read.absorption, settings),
        ),
        (
            "liquidity_sensitivity",
            pieces::liquidity_sensitivity_piece(read.sensitivity, settings),
        ),
        (
            "depth_delta_pressure",
            pieces::depth_delta_pressure_piece(read.depth_step, settings),
        ),
        (
            "liquidity_persistence",
            pieces::liquidity_persistence_piece(read.depth_risk, settings),
        ),
        ("shock", pieces::shock_piece(read.shock, settings)),
        ("trend", pieces::trend_piece(read.context, settings)),
        (
            "vwap_deviation",
            pieces::vwap_deviation_piece(read.context, settings),
        ),
        ("cvd", pieces::cvd_piece(read.deltas.clone(), settings)),
        ("hurst", pieces::hurst_piece(read.closes.clone(), settings)),
        (
            "flow_persistence",
            pieces::flow_persistence_piece(read.flow.clone(), settings),
        ),
        (
            "kalman_trend",
            pieces::kalman_trend_piece(read.kalman, settings),
        ),
        (
            "oi_delta_regime",
            pieces::oi_delta_regime_piece(read.oi, settings),
        ),
        (
            "hawkes",
            pieces::hawkes_piece(read.hawkes.clone(), settings),
        ),
        (
            "forced_flow",
            pieces::forced_flow_piece(read.liquidation, settings),
        ),
    ];
    for (rung, read) in rungs(&settings.direction.ladder)
        .into_iter()
        .zip(&read.rungs)
    {
        let on_rung = |name, piece: Result<DirectionPiece, EvidenceError>| -> Built {
            (name, piece.and_then(|piece| piece.on_rung(name, rung.role)))
        };
        let names = rung.names;
        built.extend([
            on_rung(names.trend, pieces::trend_piece(read.trend, settings)),
            on_rung(names.cvd, pieces::cvd_piece(read.deltas.clone(), settings)),
            on_rung(
                names.hurst,
                pieces::hurst_piece(read.closes.clone(), settings),
            ),
            on_rung(
                names.kalman_trend,
                pieces::kalman_trend_piece(read.kalman, settings),
            ),
            on_rung(
                names.flow_persistence,
                pieces::flow_persistence_piece(read.flow.clone(), settings),
            ),
            on_rung(
                names.oi_delta_regime,
                pieces::oi_delta_regime_piece(read.oi, settings),
            ),
        ]);
    }
    built
}
