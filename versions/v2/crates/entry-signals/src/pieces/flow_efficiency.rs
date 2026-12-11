//! Flow efficiency, ported from V1.
//!
//! Definition: how much price the aggressor flow of a window bought per unit
//! traded.
//! Formula, as in V1: `aligned = ret_bps x sign(buy - sell)`, `eff = aligned
//! / (buy + sell)`; the side is the flow's when `eff >= 0` and the opposite
//! otherwise. Side and magnitude together reduce to `v = ret_bps / (buy +
//! sell)`, which is what this piece computes; no net flow, no reading.
//! Units: base quantities and basis points in, basis points per base unit
//! out. That unit depends on the quantity scale of the asset, so the
//! saturation of 10 that V1 fixed means something different on every symbol.
//! Source: V1 formula with a fixed reliability of 0.65. Related to the
//! Amihud (2002) illiquidity ratio, "Illiquidity and Stock Returns", Journal
//! of Financial Markets 5(1); this is not that estimator.
//! Honest status: the vote always follows the price move, so flow that moved
//! the price against itself votes against the flow. Nothing is validated; the
//! threshold is this port's addition, V1 had none.
use crate::units::{BaseQuantity, PriceQuotePerBase};
use v2_operation_settings::OperationSnapshot;

use super::units;
use super::{DirectionPiece, Frozen, Measured, PieceIdentity};
use crate::{EvidenceError, EvidenceFamily, HorizonRole};

const IDENTITY: PieceIdentity = PieceIdentity {
    name: "flow_efficiency",
    family: EvidenceFamily::OrderFlow,
    role: HorizonRole::Risk,
};

/// Aggressor quantities of a window and the midpoint around it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FlowMove {
    pub buy_base: BaseQuantity,
    pub sell_base: BaseQuantity,
    pub mid_before: PriceQuotePerBase,
    pub mid_after: PriceQuotePerBase,
}

/// The signed measurement: positive votes up.
fn signed(window: FlowMove) -> Measured<f64> {
    let (buy, sell) = (window.buy_base, window.sell_base);
    let total = buy + sell;
    if !(buy >= 0.0 && sell >= 0.0 && total.is_finite()) {
        return Measured::Invalid;
    }
    let Some(return_bps) = units::change_bps(window.mid_before, window.mid_after) else {
        return Measured::Invalid;
    };
    if buy == sell {
        return Measured::Ready(0.0);
    }
    Measured::Ready(return_bps / total)
}

/// Freezes one reading as the `flow_efficiency` piece.
pub fn flow_efficiency_piece(
    reading: Frozen<FlowMove>,
    settings: &OperationSnapshot,
) -> Result<DirectionPiece, EvidenceError> {
    DirectionPiece::new(
        IDENTITY,
        settings.pieces.flow_efficiency.scale(),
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

    fn moved(buy_base: f64, sell_base: f64, mid_after: f64) -> FlowMove {
        FlowMove {
            buy_base,
            sell_base,
            mid_before: 100.0,
            mid_after,
        }
    }

    #[test]
    fn it_keeps_the_piece_invariants() {
        holds(
            flow_efficiency_piece,
            moved(3.0, 1.0, 100.2),
            moved(1.0, 3.0, 99.8),
        );
    }

    #[test]
    fn the_move_per_unit_traded_over_the_saturation_is_the_strength() {
        // 20 bps over 4 base units: 5 bps per unit, half of the saturation.
        near(strength(flow_efficiency_piece, moved(3.0, 1.0, 100.2)), 0.5);
    }

    #[test]
    fn flow_that_moved_the_price_against_itself_votes_with_the_price() {
        near(strength(flow_efficiency_piece, moved(1.0, 3.0, 100.2)), 0.5);
    }

    #[test]
    fn no_net_flow_or_a_still_price_is_no_signal() {
        let even = moved(2.0, 2.0, 100.2);
        assert_eq!(
            reason(flow_efficiency_piece, even),
            Some(Abstention::NoSignal)
        );
        let still = moved(3.0, 1.0, 100.0);
        assert_eq!(
            reason(flow_efficiency_piece, still),
            Some(Abstention::NoSignal)
        );
        let broken = moved(3.0, -1.0, 100.2);
        assert_eq!(
            reason(flow_efficiency_piece, broken),
            Some(Abstention::InputInvalid)
        );
    }
}
