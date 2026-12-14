//! The perpetual-to-spot basis as a directional piece.
//!
//! Definition: how far the perpetual trades from the spot price of the same
//! asset.
//! Formula: `v = (perp / spot - 1) x 10^4`, the `divergence_bps` metric of
//! the cross-venue evidence that `runtime-core::evidence_cross` already
//! computes. The host passes that number as it is.
//! Unit: basis points.
//! Source: the lead of futures over spot, Kawaller, Koch and Koch (1987),
//! "The Temporal Price Relationship between S&P 500 Futures and the S&P 500
//! Index", Journal of Finance 42(5).
//! Hypothesis: the perpetual leads, so a perpetual above spot votes up and
//! one below votes down. The opposite reading, a stretched basis that closes
//! from the perpetual side, is equally plausible; the sign is a hypothesis
//! for the direction scoreboard to settle.
//! Validation: none yet. The scale is a hypothesis parameter from
//! `piece_spot_perp_basis`.
use v2_operation_settings::OperationSnapshot;

use super::measure;
use super::{DirectionPiece, Frozen, Measured, PieceIdentity};
use crate::{EvidenceError, EvidenceFamily, HorizonRole};

const IDENTITY: PieceIdentity = PieceIdentity {
    name: "spot_perp_basis",
    family: EvidenceFamily::Derivatives,
    role: HorizonRole::Risk,
};

/// The signed measurement: positive votes up.
fn signed(input: f64) -> Measured<f64> {
    measure::finite(input)
}

/// Freezes one reading as the `spot_perp_basis` piece.
pub fn spot_perp_basis_piece(
    reading: Frozen<f64>,
    settings: &OperationSnapshot,
) -> Result<DirectionPiece, EvidenceError> {
    DirectionPiece::new(
        IDENTITY,
        settings.pieces.spot_perp_basis.scale(),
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
        holds(spot_perp_basis_piece, 6.0, -6.0);
    }

    #[test]
    fn the_basis_over_the_saturation_is_the_strength() {
        near(strength(spot_perp_basis_piece, 2.5), 0.25);
        near(strength(spot_perp_basis_piece, -35.0), -1.0);
    }

    #[test]
    fn a_tight_basis_is_no_signal_and_a_non_finite_one_is_invalid() {
        assert_eq!(
            reason(spot_perp_basis_piece, 1.9),
            Some(Abstention::NoSignal)
        );
        assert_eq!(
            reason(spot_perp_basis_piece, f64::NAN),
            Some(Abstention::InputInvalid)
        );
    }
}
