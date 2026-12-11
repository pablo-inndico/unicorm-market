//! Sweeps as a directional piece.
//!
//! Definition: the price range a one-sided aggressor burst walked through,
//! signed by the side that swept.
//! Formula: `v = sign x range_bps` of the `SweepReading` that
//! `entry-signals::sweep` detected; `v = 0` when no sweep was detected.
//! Unit: basis points.
//! Source: Hautsch and Huang (2012), "The Market Impact of a Limit Order",
//! Journal of Economic Dynamics and Control 36(4); see `sweep.rs`.
//! Hypothesis: a sweep is informed or forced flow and the move continues in
//! its direction. The opposite reading, exhaustion and reversal, is equally
//! plausible and only the direction scoreboard can settle it.
//! Validation: none yet. The scale is a hypothesis parameter from
//! `piece_sweep`.
use v2_operation_settings::OperationSnapshot;

use super::{DirectionPiece, Frozen, Measured, PieceIdentity};
use crate::SweepReading;
use crate::{EvidenceError, EvidenceFamily, HorizonRole};

const IDENTITY: PieceIdentity = PieceIdentity {
    name: "sweep",
    family: EvidenceFamily::OrderFlow,
    role: HorizonRole::Timing,
};

/// The signed measurement: positive votes up.
fn signed(detected: Option<SweepReading>) -> Measured<f64> {
    let Some(sweep) = detected else {
        return Measured::Ready(0.0);
    };
    if !(sweep.range_bps.is_finite() && sweep.range_bps >= 0.0) {
        return Measured::Invalid;
    }
    Measured::Ready(sweep.direction.sign() * sweep.range_bps)
}

/// Freezes one reading as the `sweep` piece.
pub fn sweep_piece(
    reading: Frozen<Option<SweepReading>>,
    settings: &OperationSnapshot,
) -> Result<DirectionPiece, EvidenceError> {
    DirectionPiece::new(
        IDENTITY,
        settings.pieces.sweep.scale(),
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
    use crate::{Direction, SweepReading};

    fn swept(direction: Direction, range_bps: f64) -> Option<SweepReading> {
        Some(SweepReading {
            direction,
            range_bps,
            quantity: 12.0,
            share: 0.9,
            prices: 4,
        })
    }

    #[test]
    fn it_keeps_the_piece_invariants() {
        holds(
            sweep_piece,
            swept(Direction::Up, 3.0),
            swept(Direction::Down, 3.0),
        );
    }

    #[test]
    fn the_range_over_the_saturation_is_the_strength() {
        near(strength(sweep_piece, swept(Direction::Up, 2.0)), 0.4);
        near(strength(sweep_piece, swept(Direction::Down, 80.0)), -1.0);
    }

    #[test]
    fn no_sweep_or_a_short_one_is_no_signal() {
        assert_eq!(reason(sweep_piece, None), Some(Abstention::NoSignal));
        assert_eq!(
            reason(sweep_piece, swept(Direction::Up, 0.9)),
            Some(Abstention::NoSignal)
        );
    }

    #[test]
    fn a_negative_or_non_finite_range_is_invalid_input() {
        for range_bps in [-1.0, f64::NAN, f64::INFINITY] {
            let sweep = swept(Direction::Up, range_bps);
            assert_eq!(reason(sweep_piece, sweep), Some(Abstention::InputInvalid));
        }
    }
}
