//! Depth-delta pressure, ported from V1 (its "order-flow imbalance").
//!
//! Definition: pressure read from how the resting depth of each side changed
//! between two consecutive observations.
//! Formula, as in V1: `bid_p = max(d_bid, 0) + max(-d_ask, 0)`, `ask_p =
//! max(-d_bid, 0) + max(d_ask, 0)`, `v = (bid_p - ask_p) / (bid_p + ask_p)`.
//! Units: base depth in, ratio in `[-1, 1]` out.
//! Source: V1 formula, a simplification of Cont, Kukanov and Stoikov (2014),
//! "The Price Impact of Order Book Events", Journal of Financial Econometrics
//! 12(1), that ignores price changes of the levels.
//! Honest status: unlike the `ofi` piece this one does not tell a depth
//! change at a fixed price from a price change of the level, so it double
//! counts moves of the best quotes. V1 used the raw ratio; the threshold and
//! saturation here are this port's hypothesis parameters. Nothing is
//! validated.
use v2_operation_settings::OperationSnapshot;

use super::{DepthChange, measure};
use super::{DirectionPiece, Frozen, Measured, PieceIdentity};
use crate::{EvidenceError, EvidenceFamily, HorizonRole};

const IDENTITY: PieceIdentity = PieceIdentity {
    name: "depth_delta_pressure",
    family: EvidenceFamily::Liquidity,
    role: HorizonRole::Timing,
};

/// The signed measurement: positive votes up.
fn signed(depth: DepthChange) -> Measured<f64> {
    if !depth.is_valid() {
        return Measured::Invalid;
    }
    let bid_delta = depth.bid_after_base - depth.bid_before_base;
    let ask_delta = depth.ask_after_base - depth.ask_before_base;
    let bid_pressure = bid_delta.max(0.0) + (-ask_delta).max(0.0);
    let ask_pressure = (-bid_delta).max(0.0) + ask_delta.max(0.0);
    measure::imbalance(bid_pressure, ask_pressure)
}

/// Freezes one reading as the `depth_delta_pressure` piece.
pub fn depth_delta_pressure_piece(
    reading: Frozen<DepthChange>,
    settings: &OperationSnapshot,
) -> Result<DirectionPiece, EvidenceError> {
    DirectionPiece::new(
        IDENTITY,
        settings.pieces.depth_delta_pressure.scale(),
        reading.then(signed),
        settings,
    )
}

#[cfg(test)]
mod spec {
    use super::*;
    use crate::Abstention;
    use crate::pieces::invariants::{holds, reason, strength};

    use crate::pieces::invariants::near;

    fn change(bid_after_base: f64, ask_after_base: f64) -> DepthChange {
        DepthChange {
            bid_before_base: 10.0,
            bid_after_base,
            ask_before_base: 10.0,
            ask_after_base,
        }
    }

    #[test]
    fn it_keeps_the_piece_invariants() {
        let up = change(13.0, 11.0);
        holds(depth_delta_pressure_piece, up, up.mirrored());
    }

    #[test]
    fn the_pressure_ratio_over_the_saturation_is_the_strength() {
        // bid_p = 3, ask_p = 1: ratio 0.5 over a saturation of 0.8.
        near(
            strength(depth_delta_pressure_piece, change(13.0, 11.0)),
            0.625,
        );
        near(
            strength(depth_delta_pressure_piece, change(7.0, 12.0)),
            -1.0,
        );
    }

    #[test]
    fn a_still_or_evenly_changing_book_is_no_signal() {
        let still = change(10.0, 10.0);
        assert_eq!(
            reason(depth_delta_pressure_piece, still),
            Some(Abstention::NoSignal)
        );
        let even = change(12.0, 12.0);
        assert_eq!(
            reason(depth_delta_pressure_piece, even),
            Some(Abstention::NoSignal)
        );
        let broken = change(f64::NAN, 10.0);
        assert_eq!(
            reason(depth_delta_pressure_piece, broken),
            Some(Abstention::InputInvalid)
        );
    }
}
