//! Forced flow from one liquidation, ported from V1.
//!
//! Definition: the pressure of the most recent liquidation order, on the side
//! of that order.
//! Formula, as in V1: `pressure = clamp(quantity / 1.0, 0, 1)` with the side
//! of the liquidation order (a sell liquidation votes down); V1 dropped it
//! after 5 000 ms. Here `v = side x quantity`, the saturation of
//! `piece_forced_flow` is that 1.0 and the validity window is those five
//! seconds in microseconds.
//! Units: base quantity in and out.
//! Source: V1 formula with a fixed reliability of 0.65; see
//! `liquidation_imbalance` for the literature.
//! Honest status: the saturation of one base unit means something different
//! on every symbol, and one order says little about the total because the
//! venue publishes at most one liquidation per symbol per second. This piece
//! and `liquidation_imbalance` read the same stream and must not be counted
//! as independent. The threshold is this port's addition. Nothing is
//! validated.
use crate::units::BaseQuantity;
use v2_operation_settings::OperationSnapshot;

use super::{DirectionPiece, Frozen, Measured, PieceIdentity};
use crate::Direction;
use crate::{EvidenceError, EvidenceFamily, HorizonRole};

const IDENTITY: PieceIdentity = PieceIdentity {
    name: "forced_flow",
    family: EvidenceFamily::ForcedFlow,
    role: HorizonRole::Timing,
};

/// One liquidation order: its side and its size in base units.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LiquidationOrder {
    /// `Up` for a buy order, which closes a short position.
    pub side: Direction,
    pub quantity_base: BaseQuantity,
}

/// The signed measurement: positive votes up.
fn signed(order: LiquidationOrder) -> Measured<f64> {
    if !(order.quantity_base.is_finite() && order.quantity_base >= 0.0) {
        return Measured::Invalid;
    }
    Measured::Ready(order.side.sign() * order.quantity_base)
}

/// Freezes one reading as the `forced_flow` piece.
pub fn forced_flow_piece(
    reading: Frozen<LiquidationOrder>,
    settings: &OperationSnapshot,
) -> Result<DirectionPiece, EvidenceError> {
    DirectionPiece::new(
        IDENTITY,
        settings.pieces.forced_flow.scale(),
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

    use crate::Direction;

    fn order(side: Direction, quantity_base: f64) -> LiquidationOrder {
        LiquidationOrder {
            side,
            quantity_base,
        }
    }

    #[test]
    fn it_keeps_the_piece_invariants() {
        holds(
            forced_flow_piece,
            order(Direction::Up, 0.4),
            order(Direction::Down, 0.4),
        );
    }

    #[test]
    fn the_quantity_up_to_one_base_unit_is_the_strength() {
        near(
            strength(forced_flow_piece, order(Direction::Down, 0.25)),
            -0.25,
        );
        near(strength(forced_flow_piece, order(Direction::Up, 30.0)), 1.0);
    }

    #[test]
    fn a_dust_order_is_no_signal_and_a_negative_quantity_is_invalid() {
        let dust = order(Direction::Up, 0.009);
        assert_eq!(reason(forced_flow_piece, dust), Some(Abstention::NoSignal));
        let negative = order(Direction::Up, -1.0);
        assert_eq!(
            reason(forced_flow_piece, negative),
            Some(Abstention::InputInvalid)
        );
    }
}
