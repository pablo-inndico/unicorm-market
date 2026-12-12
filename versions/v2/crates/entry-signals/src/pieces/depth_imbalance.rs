//! Resting depth imbalance as a directional piece.
//!
//! Definition: which side holds more of the depth resting in the context
//! band of the book.
//! Formula: `v = (bid_depth - ask_depth) / (bid_depth + ask_depth)`, the
//! `depth_imbalance` of `runtime-core::context_features`, already a `Ratio`.
//! The host passes that number as it is.
//! Unit: ratio in `[-1, 1]`.
//! Source: Cao, Hansch and Wang (2009), "The Information Content of an Open
//! Limit-Order Book", Journal of Futures Markets 29(1).
//! Hypothesis: the side with more resting depth is harder to move through,
//! so a bid-heavy book votes up and an ask-heavy one votes down.
//! Limitation: displayed depth can be withdrawn; this piece does not know
//! how long it has rested.
//! Validation: none yet. The scale is a hypothesis parameter from
//! `piece_depth_imbalance`.
use v2_operation_settings::OperationSnapshot;

use super::measure;
use super::{DirectionPiece, Frozen, Measured, PieceIdentity};
use crate::{EvidenceError, EvidenceFamily, HorizonRole};

const IDENTITY: PieceIdentity = PieceIdentity {
    name: "depth_imbalance",
    family: EvidenceFamily::Liquidity,
    role: HorizonRole::Risk,
};

/// The signed measurement: positive votes up.
fn signed(input: f64) -> Measured<f64> {
    measure::ratio(input)
}

/// Freezes one reading as the `depth_imbalance` piece.
pub fn depth_imbalance_piece(
    reading: Frozen<f64>,
    settings: &OperationSnapshot,
) -> Result<DirectionPiece, EvidenceError> {
    DirectionPiece::new(
        IDENTITY,
        settings.pieces.depth_imbalance.scale(),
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
        holds(depth_imbalance_piece, 0.3, -0.3);
    }

    #[test]
    fn the_ratio_over_the_saturation_is_the_strength() {
        near(strength(depth_imbalance_piece, 0.25), 0.5);
        near(strength(depth_imbalance_piece, -1.0), -1.0);
    }

    #[test]
    fn a_small_lean_is_no_signal_and_a_value_outside_a_ratio_is_invalid() {
        assert_eq!(
            reason(depth_imbalance_piece, 0.09),
            Some(Abstention::NoSignal)
        );
        assert_eq!(
            reason(depth_imbalance_piece, 1.01),
            Some(Abstention::InputInvalid)
        );
        assert_eq!(
            reason(depth_imbalance_piece, f64::NAN),
            Some(Abstention::InputInvalid)
        );
    }
}
