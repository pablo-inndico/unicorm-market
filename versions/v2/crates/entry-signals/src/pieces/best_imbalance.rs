//! Best-queue imbalance as a directional piece.
//!
//! Definition: which side holds more of the size resting at the best prices.
//! Formula: `v = (q_bid - q_ask) / (q_bid + q_ask)`, the `imbalance` of
//! `DepletionReading` exactly as `entry-signals::depletion` computes it.
//! Unit: ratio in `[-1, 1]`.
//! Source: Gould and Bonart (2016), "Queue Imbalance as a One-Tick-Ahead
//! Price Predictor", Market Microstructure and Liquidity 2(2).
//! Hypothesis: the heavier best queue is the harder one to consume, so a
//! bid-heavy touch votes up and an ask-heavy touch votes down.
//! Limitation: the microprice tilt carries the same information and is not a
//! second piece.
//! Validation: none yet. The published effect is one tick ahead; the scale is
//! a hypothesis parameter from `piece_best_imbalance`.
use v2_operation_settings::OperationSnapshot;

use super::measure;
use super::{DirectionPiece, Frozen, Measured, PieceIdentity};
use crate::DepletionReading;
use crate::{EvidenceError, EvidenceFamily, HorizonRole};

const IDENTITY: PieceIdentity = PieceIdentity {
    name: "best_imbalance",
    family: EvidenceFamily::Liquidity,
    role: HorizonRole::Timing,
};

/// The signed measurement: positive votes up.
fn signed(reading: DepletionReading) -> Measured<f64> {
    measure::ratio(reading.imbalance)
}

/// Freezes one reading as the `best_imbalance` piece.
pub fn best_imbalance_piece(
    reading: Frozen<DepletionReading>,
    settings: &OperationSnapshot,
) -> Result<DirectionPiece, EvidenceError> {
    DirectionPiece::new(
        IDENTITY,
        settings.pieces.best_imbalance.scale(),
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

    fn touch(imbalance: f64) -> DepletionReading {
        DepletionReading {
            bid_depletion: 0.0,
            ask_depletion: 0.0,
            imbalance,
        }
    }

    #[test]
    fn it_keeps_the_piece_invariants() {
        holds(best_imbalance_piece, touch(0.8), touch(-0.8));
    }

    #[test]
    fn the_imbalance_is_the_strength() {
        near(strength(best_imbalance_piece, touch(0.75)), 0.75);
        near(strength(best_imbalance_piece, touch(-1.0)), -1.0);
    }

    #[test]
    fn a_balanced_touch_is_no_signal_and_a_value_outside_a_ratio_is_invalid() {
        assert_eq!(
            reason(best_imbalance_piece, touch(0.59)),
            Some(Abstention::NoSignal)
        );
        assert_eq!(
            reason(best_imbalance_piece, touch(1.01)),
            Some(Abstention::InputInvalid)
        );
        assert_eq!(
            reason(best_imbalance_piece, touch(f64::NAN)),
            Some(Abstention::InputInvalid)
        );
    }
}
