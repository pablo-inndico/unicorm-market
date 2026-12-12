//! Best-queue depletion as a directional piece.
//!
//! Definition: how much more of its peak the best ask queue has lost than the
//! best bid queue.
//! Formula: `v = ask_depletion - bid_depletion`, both from
//! `DepletionReading` exactly as `entry-signals::depletion` computes them
//! (`depletion = 1 - q_now / max(q since this price became best)`).
//! Unit: fraction of the peak queue, so `v` is in `[-1, 1]`.
//! Source: Cont and de Larrard (2013), "Price Dynamics in a Markovian Limit
//! Order Market", SIAM J. Financial Mathematics 4(1); see `depletion.rs`.
//! Hypothesis: the side whose best queue is being consumed gives way first,
//! so a depleted ask votes up and a depleted bid votes down.
//! Validation: none yet. The scale is a hypothesis parameter from
//! `piece_queue_depletion`.
use v2_operation_settings::OperationSnapshot;

use super::{DirectionPiece, Frozen, Measured, PieceIdentity};
use crate::DepletionReading;
use crate::{EvidenceError, EvidenceFamily, HorizonRole};

const IDENTITY: PieceIdentity = PieceIdentity {
    name: "queue_depletion",
    family: EvidenceFamily::Liquidity,
    role: HorizonRole::Timing,
};

/// The signed measurement: positive votes up.
fn signed(reading: DepletionReading) -> Measured<f64> {
    let unit = |value: f64| (0.0..=1.0).contains(&value);
    if !(unit(reading.bid_depletion) && unit(reading.ask_depletion)) {
        return Measured::Invalid;
    }
    Measured::Ready(reading.ask_depletion - reading.bid_depletion)
}

/// Freezes one reading as the `queue_depletion` piece.
pub fn queue_depletion_piece(
    reading: Frozen<DepletionReading>,
    settings: &OperationSnapshot,
) -> Result<DirectionPiece, EvidenceError> {
    DirectionPiece::new(
        IDENTITY,
        settings.pieces.queue_depletion.scale(),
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

    fn queues(bid_depletion: f64, ask_depletion: f64) -> DepletionReading {
        DepletionReading {
            bid_depletion,
            ask_depletion,
            imbalance: 0.0,
        }
    }

    #[test]
    fn it_keeps_the_piece_invariants() {
        holds(queue_depletion_piece, queues(0.1, 0.9), queues(0.9, 0.1));
    }

    #[test]
    fn the_depletion_difference_is_the_strength() {
        near(strength(queue_depletion_piece, queues(0.25, 1.0)), 0.75);
        near(strength(queue_depletion_piece, queues(1.0, 0.0)), -1.0);
    }

    #[test]
    fn two_queues_depleted_alike_are_no_signal() {
        let alike = queues(0.9, 0.9);
        assert_eq!(
            reason(queue_depletion_piece, alike),
            Some(Abstention::NoSignal)
        );
        let close = queues(0.4, 0.9);
        assert_eq!(
            reason(queue_depletion_piece, close),
            Some(Abstention::NoSignal)
        );
    }

    #[test]
    fn a_depletion_outside_zero_to_one_is_invalid_input() {
        for reading in [queues(-0.1, 0.9), queues(0.1, 1.1), queues(f64::NAN, 0.9)] {
            assert_eq!(
                reason(queue_depletion_piece, reading),
                Some(Abstention::InputInvalid)
            );
        }
    }
}
