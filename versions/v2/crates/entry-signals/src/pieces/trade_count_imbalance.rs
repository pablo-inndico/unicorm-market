//! Aggressor trade-count imbalance as a directional piece.
//!
//! Definition: the share of the trades of the window that buyers initiated
//! minus the share sellers initiated, each trade counting once whatever its
//! size.
//! Formula: `v = (n_buy - n_sell) / n`, the `side_persistence` metric of the
//! `executed-flow-v1` evidence that `runtime-core::evidence_flow` already
//! computes. The host passes that number as it is.
//! Unit: ratio in `[-1, 1]`.
//! Source: Jones, Kaul and Lipson (1994), "Transactions, Volume, and
//! Volatility", Review of Financial Studies 7(4): the number of trades, not
//! their size, carries the information.
//! Hypothesis: many trades on one side, whatever their size, mark persistent
//! one-sided demand that continues.
//! Validation: none yet. The scale is a hypothesis parameter from
//! `piece_trade_count_imbalance`.
use v2_operation_settings::OperationSnapshot;

use super::measure;
use super::{DirectionPiece, Frozen, Measured, PieceIdentity};
use crate::{EvidenceError, EvidenceFamily, HorizonRole};

const IDENTITY: PieceIdentity = PieceIdentity {
    name: "trade_count_imbalance",
    family: EvidenceFamily::OrderFlow,
    role: HorizonRole::Risk,
};

/// The signed measurement: positive votes up.
fn signed(input: f64) -> Measured<f64> {
    measure::ratio(input)
}

/// Freezes one reading as the `trade_count_imbalance` piece.
pub fn trade_count_imbalance_piece(
    reading: Frozen<f64>,
    settings: &OperationSnapshot,
) -> Result<DirectionPiece, EvidenceError> {
    DirectionPiece::new(
        IDENTITY,
        settings.pieces.trade_count_imbalance.scale(),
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
        holds(trade_count_imbalance_piece, 0.5, -0.5);
    }

    #[test]
    fn the_ratio_over_the_saturation_is_the_strength() {
        near(strength(trade_count_imbalance_piece, 0.4), 0.5);
        near(strength(trade_count_imbalance_piece, -1.0), -1.0);
    }

    #[test]
    fn a_small_lean_is_no_signal_and_a_value_outside_a_ratio_is_invalid() {
        assert_eq!(
            reason(trade_count_imbalance_piece, 0.19),
            Some(Abstention::NoSignal)
        );
        assert_eq!(
            reason(trade_count_imbalance_piece, 1.01),
            Some(Abstention::InputInvalid)
        );
        assert_eq!(
            reason(trade_count_imbalance_piece, f64::NAN),
            Some(Abstention::InputInvalid)
        );
    }
}
