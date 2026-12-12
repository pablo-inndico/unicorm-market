//! Order-flow imbalance as a directional piece.
//!
//! Definition: the score of the slow order-flow imbalance against its own
//! recent scale, counted only while the fast window agrees with it.
//! Formula: `v = z` when `fast x z > 0`, otherwise `v = 0`; `z` is
//! `OfiReading::z` exactly as `entry-signals::ofi` computes it.
//! Unit: z-score (multiples of the rolling RMS of the slow flow).
//! Source: Cont, Kukanov and Stoikov (2014), "The Price Impact of Order Book
//! Events", Journal of Financial Econometrics 12(1); see `ofi.rs`.
//! Hypothesis: unusual, confirmed buying pressure at the best quotes precedes
//! an upward move at the timing horizon; mirrored for selling.
//! Validation: none yet. The direction scoreboard measures it; the scale is a
//! hypothesis parameter from `piece_ofi`.
use v2_operation_settings::OperationSnapshot;

use super::{DirectionPiece, Frozen, Measured, PieceIdentity};
use crate::OfiReading;
use crate::{EvidenceError, EvidenceFamily, HorizonRole};

const IDENTITY: PieceIdentity = PieceIdentity {
    name: "ofi",
    family: EvidenceFamily::OrderFlow,
    role: HorizonRole::Timing,
};

/// The signed measurement: positive votes up.
fn signed(reading: OfiReading) -> Measured<f64> {
    if !(reading.fast.is_finite() && reading.z.is_finite()) {
        return Measured::Invalid;
    }
    if reading.fast * reading.z <= 0.0 {
        return Measured::Ready(0.0);
    }
    Measured::Ready(reading.z)
}

/// Freezes one reading as the `ofi` piece.
pub fn ofi_piece(
    reading: Frozen<OfiReading>,
    settings: &OperationSnapshot,
) -> Result<DirectionPiece, EvidenceError> {
    DirectionPiece::new(
        IDENTITY,
        settings.pieces.ofi.scale(),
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

    fn flow(fast: f64, z: f64) -> OfiReading {
        OfiReading { fast, slow: z, z }
    }

    #[test]
    fn it_keeps_the_piece_invariants() {
        holds(ofi_piece, flow(1.0, 4.0), flow(-1.0, -4.0));
    }

    #[test]
    fn the_score_over_the_saturation_is_the_strength() {
        near(strength(ofi_piece, flow(0.5, 4.0)), 0.8);
        near(strength(ofi_piece, flow(-0.5, -50.0)), -1.0);
    }

    #[test]
    fn a_score_the_fast_window_does_not_confirm_is_no_signal() {
        assert_eq!(
            reason(ofi_piece, flow(-1.0, 4.0)),
            Some(Abstention::NoSignal)
        );
        assert_eq!(
            reason(ofi_piece, flow(0.0, 4.0)),
            Some(Abstention::NoSignal)
        );
        assert_eq!(
            reason(ofi_piece, flow(1.0, 2.4)),
            Some(Abstention::NoSignal)
        );
    }

    #[test]
    fn a_non_finite_reading_is_invalid_input() {
        assert_eq!(
            reason(ofi_piece, flow(f64::NAN, 4.0)),
            Some(Abstention::InputInvalid)
        );
        assert_eq!(
            reason(ofi_piece, flow(1.0, f64::INFINITY)),
            Some(Abstention::InputInvalid)
        );
    }
}
