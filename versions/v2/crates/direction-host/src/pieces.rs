//! Every directional piece the host can feed, built from one frozen
//! decision input. Building is pure: the same input and settings give
//! the same pieces.
//!
//! Left out on purpose: `top_account_change` and `top_position_change`
//! (their readings live in the observation pipeline and do not reach the
//! post-accept evidence seam), `composite_v1` (it re-weights other votes
//! instead of measuring the market) and the unsigned gauges (they have no
//! side and never vote).
use v2_entry_signals::pieces::{self, DirectionPiece};
use v2_entry_signals::{EvidenceError, HorizonRole};
use v2_operation_settings::OperationSnapshot;

use crate::input::DecisionInput;
use crate::rungs::rungs;

/// A piece under its name, or the reason it could not be built.
pub(crate) type Built = (&'static str, Result<DirectionPiece, EvidenceError>);

/// A piece under its name with the window its measurement is defined
/// over, in microseconds; zero for a reading of one instant.
type Planned = (&'static str, u64, Result<DirectionPiece, EvidenceError>);

const MINUTE_US: u64 = 60_000_000;
const DAY_US: u64 = 86_400_000_000;

/// The pieces of `input` under `settings`: those read from the accepted
/// evidence snapshot, those read from the rolling state at their own
/// horizon, and the six window-parametrised ones once per slow rung.
///
/// Every piece declares the window it observed, and a piece whose window
/// is shorter than its slow role asks is re-assigned to Risk or Timing
/// (`DirectionPiece::observing`).
pub(crate) fn build(input: &DecisionInput, settings: &OperationSnapshot) -> Vec<Built> {
    let ladder = &settings.direction.ladder;
    let observed_us = input.observed_us;
    let session_us = input.instant().exchange_time_us() % DAY_US;
    let declare = |(name, nominal_us, piece): Planned| -> Built {
        let existed_us = existed(name, observed_us, session_us);
        let declared = |piece: DirectionPiece| {
            let piece = piece.observing(nominal_us, existed_us, ladder);
            let slow = matches!(piece.role(), HorizonRole::Thesis | HorizonRole::Context);
            // A slow piece speaks only for a move spread over its window.
            piece.confirmed(!slow || input.spread(nominal_us.min(existed_us)))
        };
        (name, piece.map(declared))
    };
    plan(input, settings).into_iter().map(declare).collect()
}

/// History a piece can have seen: that of the state, and for the VWAP,
/// which is that of the UTC day so far, no more than the day.
fn existed(name: &str, observed_us: u64, session_us: u64) -> u64 {
    if name == "vwap_deviation" {
        observed_us.min(session_us)
    } else {
        observed_us
    }
}

/// The windows the slow pieces declare at `now_us`, each once.
pub(crate) fn slow_windows(
    settings: &OperationSnapshot,
    now_us: u64,
    observed_us: u64,
) -> Vec<u64> {
    let ladder = &settings.direction.ladder;
    let mut windows: Vec<u64> = rungs(ladder).iter().map(|rung| rung.window_us).collect();
    windows.push(settings.context.trend_minutes * MINUTE_US);
    windows.push(settings.pieces.hurst.bars as u64 * MINUTE_US);
    windows.push(DAY_US.min(now_us % DAY_US));
    for window in &mut windows {
        *window = (*window).min(observed_us);
    }
    windows.sort_unstable();
    windows.dedup();
    windows
}

/// Every piece with the window its measurement is defined over.
pub(crate) fn plan(input: &DecisionInput, settings: &OperationSnapshot) -> Vec<Planned> {
    let read = input.readings();
    let (keys, ladder) = (&settings.pieces, &settings.direction.ladder);
    let step_us = settings.direction.host.grid_step_us;
    let [risk_fast_us, _] = ladder.risk_us();
    let [timing_fast_us, timing_slow_us] = ladder.timing_us();
    let mut built: Vec<Planned> = vec![
        // Read by the evidence stage over its own short windows.
        (
            "trade_imbalance",
            0,
            pieces::trade_imbalance_piece(input.trade_imbalance, settings),
        ),
        (
            "trade_count_imbalance",
            0,
            pieces::trade_count_imbalance_piece(input.trade_count_imbalance, settings),
        ),
        (
            "multi_level_ofi",
            0,
            pieces::multi_level_ofi_piece(input.book_flow, settings),
        ),
        (
            "liquidation_imbalance",
            0,
            pieces::liquidation_imbalance_piece(input.liquidated, settings),
        ),
        (
            "spot_perp_basis",
            0,
            pieces::spot_perp_basis_piece(input.basis_bps, settings),
        ),
        (
            "ofi",
            settings.ofi.slow_window_ms * 1_000,
            pieces::ofi_piece(read.ofi, settings),
        ),
        (
            "queue_depletion",
            0,
            pieces::queue_depletion_piece(read.depletion, settings),
        ),
        (
            "best_imbalance",
            0,
            pieces::best_imbalance_piece(read.depletion, settings),
        ),
        (
            "sweep",
            settings.sweep.window_ms * 1_000,
            pieces::sweep_piece(read.sweep, settings),
        ),
        (
            "depth_imbalance",
            0,
            pieces::depth_imbalance_piece(read.depth_imbalance, settings),
        ),
        (
            "flow_efficiency",
            risk_fast_us,
            pieces::flow_efficiency_piece(read.flow_move, settings),
        ),
        (
            "absorption",
            timing_slow_us,
            pieces::absorption_piece(read.absorption, settings),
        ),
        (
            "liquidity_sensitivity",
            risk_fast_us,
            pieces::liquidity_sensitivity_piece(read.sensitivity, settings),
        ),
        (
            "depth_delta_pressure",
            timing_fast_us,
            pieces::depth_delta_pressure_piece(read.depth_step, settings),
        ),
        (
            "liquidity_persistence",
            risk_fast_us,
            pieces::liquidity_persistence_piece(read.depth_risk, settings),
        ),
        (
            "shock",
            2 * timing_slow_us,
            pieces::shock_piece(read.shock, settings),
        ),
        (
            "trend",
            settings.context.trend_minutes * MINUTE_US,
            pieces::trend_piece(read.context, settings),
        ),
        (
            "vwap_deviation",
            DAY_US,
            pieces::vwap_deviation_piece(read.context, settings),
        ),
        (
            "cvd",
            keys.cvd.minutes as u64 * MINUTE_US,
            pieces::cvd_piece(read.deltas.clone(), settings),
        ),
        (
            "hurst",
            keys.hurst.bars as u64 * MINUTE_US,
            pieces::hurst_piece(read.closes.clone(), settings),
        ),
        (
            "flow_persistence",
            keys.flow_persistence.window as u64 * step_us,
            pieces::flow_persistence_piece(read.flow.clone(), settings),
        ),
        (
            "kalman_trend",
            keys.kalman_trend.min_observations as u64 * step_us,
            pieces::kalman_trend_piece(read.kalman, settings),
        ),
        // Two consecutive open-interest samples: one sampling period.
        (
            "oi_delta_regime",
            0,
            pieces::oi_delta_regime_piece(read.oi, settings),
        ),
        (
            "hawkes",
            ladder.context_us()[0],
            pieces::hawkes_piece(read.hawkes.clone(), settings),
        ),
        (
            "forced_flow",
            0,
            pieces::forced_flow_piece(read.liquidation, settings),
        ),
    ];
    for (rung, read) in rungs(ladder).into_iter().zip(&read.rungs) {
        let on_rung = |name, piece: Result<DirectionPiece, EvidenceError>| -> Planned {
            let piece = piece.and_then(|piece| piece.on_rung(name, rung.role));
            (name, rung.window_us, piece)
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
