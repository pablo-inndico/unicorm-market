//! Top-trader position change as a directional piece.
//!
//! Definition: the relative change of the long-to-short ratio of the top
//! traders, by position size, between two consecutive publications.
//! Formula: `v = ratio_now / ratio_before - 1`, the qualified change that
//! `market-observation::positioning::top_position` already computes. The host
//! passes that number as it is.
//! Unit: fraction (0.01 is one percent).
//! Source: positioning of large accounts as information, Bessembinder and
//! Seguin (1993), "Price Volatility, Trading Volume, and Market Depth:
//! Evidence from Futures Markets", Journal of Financial and Quantitative
//! Analysis 28(1). No published result exists for this venue's ratio.
//! Hypothesis: top traders adding to longs votes up and adding to shorts
//! votes down. Fading them is the opposite and equally plausible reading.
//! Limitation: the venue publishes this ratio every five minutes at best.
//! Validation: none yet. The scale is a hypothesis parameter from
//! `piece_top_position_change`.
use v2_operation_settings::OperationSnapshot;

use super::measure;
use super::{DirectionPiece, Frozen, Measured, PieceIdentity};
use crate::{EvidenceError, EvidenceFamily, HorizonRole};

const IDENTITY: PieceIdentity = PieceIdentity {
    name: "top_position_change",
    family: EvidenceFamily::Positioning,
    role: HorizonRole::Context,
};

/// The signed measurement: positive votes up.
fn signed(input: f64) -> Measured<f64> {
    measure::finite(input)
}

/// Freezes one reading as the `top_position_change` piece.
pub fn top_position_change_piece(
    reading: Frozen<f64>,
    settings: &OperationSnapshot,
) -> Result<DirectionPiece, EvidenceError> {
    DirectionPiece::new(
        IDENTITY,
        settings.pieces.top_position_change.scale(),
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
        holds(top_position_change_piece, 0.03, -0.03);
    }

    #[test]
    fn the_change_over_the_saturation_is_the_strength() {
        near(strength(top_position_change_piece, 0.02), 0.4);
        near(strength(top_position_change_piece, -0.5), -1.0);
    }

    #[test]
    fn a_still_ratio_is_no_signal_and_a_non_finite_change_is_invalid() {
        assert_eq!(
            reason(top_position_change_piece, 0.009),
            Some(Abstention::NoSignal)
        );
        assert_eq!(
            reason(top_position_change_piece, f64::NAN),
            Some(Abstention::InputInvalid)
        );
    }
}
