//! Liquidity persistence, ported from V1.
//!
//! Definition: which side of the book kept more of its resting depth between
//! two consecutive observations.
//! Formula, as in V1: `persistence(p, c) = clamp(1 - |c - p| / p, 0, 1)` per
//! side; `v = persistence_bid - persistence_ask`. V1 voted long above 0.05
//! and short below -0.05; that gate is the threshold of this piece.
//! Units: base depth in, fraction in `[-1, 1]` out.
//! Source: V1 formula. Fleeting liquidity is described by Hasbrouck and Saar
//! (2009), "Technology and Liquidity Provision: The Blurring of Traditional
//! Stock Exchanges", Journal of Financial Markets 12(2).
//! Honest status: depth that grew counts as not persistent exactly like depth
//! that left, because the formula uses the absolute change. V1 reported
//! `1 - mean(ephemeral)` as reliability; that is not carried here. Nothing is
//! validated.
use v2_operation_settings::OperationSnapshot;

use super::{DepthChange, measure};
use super::{DirectionPiece, Frozen, Measured, PieceIdentity};
use crate::{EvidenceError, EvidenceFamily, HorizonRole};

const IDENTITY: PieceIdentity = PieceIdentity {
    name: "liquidity_persistence",
    family: EvidenceFamily::Liquidity,
    role: HorizonRole::Risk,
};

/// The signed measurement: positive votes up.
fn signed(depth: DepthChange) -> Measured<f64> {
    if !depth.is_valid() || depth.bid_before_base == 0.0 || depth.ask_before_base == 0.0 {
        return Measured::Invalid;
    }
    let persistence =
        |before: f64, after: f64| measure::unit(1.0 - (after - before).abs() / before);
    Measured::Ready(
        persistence(depth.bid_before_base, depth.bid_after_base)
            - persistence(depth.ask_before_base, depth.ask_after_base),
    )
}

/// Freezes one reading as the `liquidity_persistence` piece.
pub fn liquidity_persistence_piece(
    reading: Frozen<DepthChange>,
    settings: &OperationSnapshot,
) -> Result<DirectionPiece, EvidenceError> {
    DirectionPiece::new(
        IDENTITY,
        settings.pieces.liquidity_persistence.scale(),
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

    fn change(bid_after_base: f64, ask_after_base: f64) -> DepthChange {
        DepthChange {
            bid_before_base: 10.0,
            bid_after_base,
            ask_before_base: 10.0,
            ask_after_base,
        }
    }

    #[test]
    fn it_keeps_the_piece_invariants() {
        let up = change(10.0, 4.0);
        holds(liquidity_persistence_piece, up, up.mirrored());
    }

    #[test]
    fn the_persistence_difference_is_the_strength() {
        near(
            strength(liquidity_persistence_piece, change(10.0, 4.0)),
            0.6,
        );
        near(
            strength(liquidity_persistence_piece, change(0.0, 10.0)),
            -1.0,
        );
    }

    #[test]
    fn depth_that_grew_counts_like_depth_that_left() {
        near(
            strength(liquidity_persistence_piece, change(10.0, 16.0)),
            0.6,
        );
    }

    #[test]
    fn two_sides_that_held_alike_are_no_signal_and_an_empty_side_is_invalid() {
        let alike = change(9.0, 9.4);
        assert_eq!(
            reason(liquidity_persistence_piece, alike),
            Some(Abstention::NoSignal)
        );
        let empty = DepthChange {
            bid_before_base: 0.0,
            ..change(1.0, 1.0)
        };
        assert_eq!(
            reason(liquidity_persistence_piece, empty),
            Some(Abstention::InputInvalid)
        );
    }
}
