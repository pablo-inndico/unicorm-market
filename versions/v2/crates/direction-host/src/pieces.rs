//! Every directional piece the host can feed, built from one frozen
//! decision input. Building is pure: the same input and settings give
//! the same pieces.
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

/// Slow pieces that read a range rather than a move: the persistence of
/// a move over the window does not apply to them.
const NOT_MOVES: [&str; 1] = ["channel_edge"];

/// The pieces of `input` under `settings`: those read from the accepted
/// evidence snapshot, those read from the rolling state at their own
/// horizon, and the four window-parametrised ones once per slow rung.
///
/// Every piece declares the window it observed, and a piece whose window
/// is shorter than its slow role asks is re-assigned to Risk or Timing
/// (`DirectionPiece::observing`).
pub(crate) fn build(input: &DecisionInput, settings: &OperationSnapshot) -> Vec<Built> {
    let ladder = &settings.direction.ladder;
    let observed_us = input.observed_us;
    let hold = settings.direction.fusion.hold_slow_votes;
    let declare = |(name, nominal_us, piece): Planned| -> Built {
        let declared = |piece: DirectionPiece| {
            let piece = piece.observing(nominal_us, observed_us, ladder);
            let slow = matches!(piece.role(), HorizonRole::Thesis | HorizonRole::Context);
            // A slow piece that reads a move speaks only for a move spread
            // over its window; the channel reads a range, not a move.
            let move_reading = !NOT_MOVES.contains(&name);
            let piece = piece
                .confirmed(!(slow && move_reading) || input.spread(nominal_us.min(observed_us)));
            // A slow move keeps the side it voted for while its reading
            // keeps that sign; the channel has its own rule.
            let held = (hold && slow && move_reading).then(|| input.held.side(name));
            piece.holding(held.flatten())
        };
        (name, piece.map(declared))
    };
    plan(input, settings).into_iter().map(declare).collect()
}

/// The windows the slow pieces declare, each once and none longer than
/// the `observed_us` of history the state has.
pub(crate) fn slow_windows(settings: &OperationSnapshot, observed_us: u64) -> Vec<u64> {
    let ladder = &settings.direction.ladder;
    let mut windows: Vec<u64> = rungs(ladder).iter().map(|rung| rung.window_us).collect();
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
            pieces::spot_perp_basis_piece(
                if settings.direction.basis.baseline_us > 0 {
                    input.basis_shift
                } else {
                    input.basis_bps
                },
                settings,
            ),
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
            "absorption",
            timing_slow_us,
            pieces::absorption_piece(read.absorption, settings),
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
            "flow_persistence",
            keys.flow_persistence.window as u64 * step_us,
            pieces::flow_persistence_piece(read.flow.clone(), settings),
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
    if settings.direction.channel.enabled {
        built.push((
            "channel_edge",
            ladder.thesis_us,
            pieces::channel_edge_piece(read.channel, settings),
        ));
    }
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
                names.flow_persistence,
                pieces::flow_persistence_piece(read.flow.clone(), settings),
            ),
            on_rung(
                names.oi_delta_regime,
                pieces::oi_delta_regime_piece(read.oi, settings),
            ),
            on_rung(
                names.liquidation_pressure,
                pieces::liquidation_pressure_piece(read.forced, settings),
            ),
            on_rung(
                names.spot_lead,
                pieces::spot_lead_piece(read.spot, settings),
            ),
        ]);
    }
    built
}
