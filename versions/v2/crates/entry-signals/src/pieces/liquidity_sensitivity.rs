//! Liquidity-adjusted sensitivity, ported from V1.
//!
//! Definition: how much the price moved per unit of net aggressor flow and
//! per unit of the depth that was available to absorb it.
//! Formula, as in V1: `signed_flow = buy - sell`, `depth = mean(depth
//! before, depth after)` with each depth the sum of both sides,
//! `sensitivity = |ret_bps| / (|signed_flow| x depth)`; the side is the
//! sign of the price move. Here `v = sign(ret_bps) x sensitivity`.
//! Units: base quantities and depth, prices in; basis points per squared
//! base unit out, so the scale depends on the asset.
//! Source: V1 formula with a fixed reliability of 0.62; in the family of
//! Kyle's lambda (Kyle 1985, Econometrica 53(6)), which it is not.
//! Honest status: the vote always follows the price move and only its
//! size depends on flow and depth. The saturation of 1.0 is the V1
//! strength scale; the threshold is this port's addition. Nothing is
//! validated.
use v2_operation_settings::OperationSnapshot;

use super::{
    DepthChange, DirectionPiece, FlowMove, Frozen, Measured, PieceIdentity, measure, units,
};
use crate::{EvidenceError, EvidenceFamily, HorizonRole};

const IDENTITY: PieceIdentity = PieceIdentity {
    name: "liquidity_sensitivity",
    family: EvidenceFamily::Liquidity,
    role: HorizonRole::Risk,
};

/// Flow, price and depth around one window.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SensitivityWindow {
    pub flow: FlowMove,
    pub depth: DepthChange,
}

/// The signed measurement: positive votes up.
fn signed(window: SensitivityWindow) -> Measured<f64> {
    let (flow, depth) = (window.flow, window.depth);
    let signed_flow = flow.buy_base - flow.sell_base;
    let before = depth.bid_before_base + depth.ask_before_base;
    let after = depth.bid_after_base + depth.ask_after_base;
    let available = (before + after) / 2.0;
    let amounts = flow.buy_base >= 0.0 && flow.sell_base >= 0.0 && signed_flow.is_finite();
    if !(amounts && depth.is_valid() && available > 0.0) {
        return Measured::Invalid;
    }
    if signed_flow == 0.0 {
        return Measured::Ready(0.0);
    }
    let Some(return_bps) = units::change_bps(flow.mid_before, flow.mid_after) else {
        return Measured::Invalid;
    };
    measure::finite(return_bps / (signed_flow.abs() * available))
}

/// Freezes one reading as the `liquidity_sensitivity` piece.
pub fn liquidity_sensitivity_piece(
    reading: Frozen<SensitivityWindow>,
    settings: &OperationSnapshot,
) -> Result<DirectionPiece, EvidenceError> {
    let scale = settings.pieces.liquidity_sensitivity.scale();
    DirectionPiece::new(IDENTITY, scale, reading.then(signed), settings)
}

#[cfg(test)]
mod spec {
    use super::*;
    use crate::pieces::invariants::{holds, near, strength};

    fn window(buy_base: f64, sell_base: f64, mid_after: f64) -> SensitivityWindow {
        SensitivityWindow {
            flow: FlowMove {
                buy_base,
                sell_base,
                mid_before: 100.0,
                mid_after,
            },
            depth: DepthChange {
                bid_before_base: 4.0,
                bid_after_base: 6.0,
                ask_before_base: 5.0,
                ask_after_base: 5.0,
            },
        }
    }

    #[test]
    fn the_move_per_unit_of_flow_and_depth_votes_with_the_price() {
        // 20 bps over (|3 - 1| x mean(9, 11)) = 20 / 20 = 1.0
        near(
            strength(liquidity_sensitivity_piece, window(3.0, 1.0, 100.2)),
            1.0,
        );
        // 5 bps over 20 = 0.25
        near(
            strength(liquidity_sensitivity_piece, window(3.0, 1.0, 100.05)),
            0.25,
        );
        holds(
            liquidity_sensitivity_piece,
            window(3.0, 1.0, 100.2),
            window(1.0, 3.0, 99.8),
        );
    }

    #[test]
    fn no_net_flow_is_no_signal_and_amounts_that_cannot_be_are_invalid() {
        use crate::Abstention;
        use crate::pieces::invariants::reason;
        let even = window(2.0, 2.0, 100.2);
        assert_eq!(
            reason(liquidity_sensitivity_piece, even),
            Some(Abstention::NoSignal)
        );
        let still = window(3.0, 1.0, 100.0);
        assert_eq!(
            reason(liquidity_sensitivity_piece, still),
            Some(Abstention::NoSignal)
        );
        let negative = window(3.0, -1.0, 100.2);
        assert_eq!(
            reason(liquidity_sensitivity_piece, negative),
            Some(Abstention::InputInvalid)
        );
        let mut empty = window(3.0, 1.0, 100.2);
        empty.depth = DepthChange {
            bid_before_base: 0.0,
            bid_after_base: 0.0,
            ask_before_base: 0.0,
            ask_after_base: 0.0,
        };
        assert_eq!(
            reason(liquidity_sensitivity_piece, empty),
            Some(Abstention::InputInvalid)
        );
    }
}
