//! Aggressor notional imbalance as a directional piece.
//!
//! Definition: the share of the traded notional of the window that buyers
//! initiated minus the share sellers initiated.
//! Formula: `v = (buy_quote - sell_quote) / (buy_quote + sell_quote)`, the
//! `buy_sell_imbalance` metric of the `executed-flow-v1` evidence that
//! `runtime-core::evidence_flow` already computes. The host passes that
//! number as it is.
//! Unit: ratio in `[-1, 1]`.
//! Source: Chordia, Roll and Subrahmanyam (2002), "Order Imbalance,
//! Liquidity, and Market Returns", Journal of Financial Economics 65(1).
//! Hypothesis: aggressors leaning one way keep pushing the price that way
//! over the next seconds.
//! Limitation: aggregate trades identify the aggressor side, not who traded.
//! Validation: none yet. The scale is a hypothesis parameter from
//! `piece_trade_imbalance`.
use v2_operation_settings::OperationSnapshot;

use super::measure;
use super::{DirectionPiece, Frozen, Measured, PieceIdentity};
use crate::{EvidenceError, EvidenceFamily, HorizonRole};

const IDENTITY: PieceIdentity = PieceIdentity {
    name: "trade_imbalance",
    family: EvidenceFamily::OrderFlow,
    role: HorizonRole::Risk,
};

/// The signed measurement: positive votes up.
fn signed(input: f64) -> Measured<f64> {
    measure::ratio(input)
}

/// Freezes one reading as the `trade_imbalance` piece.
pub fn trade_imbalance_piece(
    reading: Frozen<f64>,
    settings: &OperationSnapshot,
) -> Result<DirectionPiece, EvidenceError> {
    DirectionPiece::new(
        IDENTITY,
        settings.pieces.trade_imbalance.scale(),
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

    #[test]
    fn it_keeps_the_piece_invariants() {
        holds(trade_imbalance_piece, 0.5, -0.5);
    }

    #[test]
    fn the_ratio_over_the_saturation_is_the_strength() {
        near(strength(trade_imbalance_piece, 0.4), 0.5);
        near(strength(trade_imbalance_piece, -1.0), -1.0);
    }

    #[test]
    fn a_small_lean_is_no_signal_and_a_value_outside_a_ratio_is_invalid() {
        assert_eq!(
            reason(trade_imbalance_piece, 0.19),
            Some(Abstention::NoSignal)
        );
        assert_eq!(
            reason(trade_imbalance_piece, 1.01),
            Some(Abstention::InputInvalid)
        );
        assert_eq!(
            reason(trade_imbalance_piece, f64::NAN),
            Some(Abstention::InputInvalid)
        );
    }
}
