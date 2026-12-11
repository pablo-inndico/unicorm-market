//! Multi-level order-flow imbalance as a directional piece.
//!
//! Definition: the net of the depth added and removed across the tracked
//! levels, as a share of all the depth that changed.
//! Formula: `v = net_quote / (added_quote + reduced_quote)`, with the three
//! amounts being `multi_level_ofi_quote`, `depth_addition_quote` and
//! `depth_reduction_quote` of the liquidity evidence that
//! `runtime-core::evidence_liquidity` already computes.
//! Unit: quote amounts in, ratio in `[-1, 1]` out.
//! Source: Xu, Gould and Howison (2018), "Multi-Level Order-Flow Imbalance in
//! a Limit Order Book", Market Microstructure and Liquidity 4(3-4).
//! Hypothesis: depth building on the bid and leaving the ask precedes an
//! upward move; mirrored for the ask.
//! Note: dividing by the gross change is this piece's normalization so that
//! the reading has a bounded unit; the paper regresses the raw amount.
//! Validation: none yet. The scale is a hypothesis parameter from
//! `piece_multi_level_ofi`.
use crate::units::QuoteAmount;
use v2_operation_settings::OperationSnapshot;

use super::{DirectionPiece, Frozen, Measured, PieceIdentity};
use crate::{EvidenceError, EvidenceFamily, HorizonRole};

const IDENTITY: PieceIdentity = PieceIdentity {
    name: "multi_level_ofi",
    family: EvidenceFamily::Liquidity,
    role: HorizonRole::Timing,
};

/// Depth that changed across the tracked levels, in quote units.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BookFlow {
    /// Bid-side change minus ask-side change, signed.
    pub net_quote: QuoteAmount,
    pub added_quote: QuoteAmount,
    pub reduced_quote: QuoteAmount,
}

/// The signed measurement: positive votes up.
fn signed(flow: BookFlow) -> Measured<f64> {
    let gross = flow.added_quote + flow.reduced_quote;
    let amounts = flow.added_quote >= 0.0 && flow.reduced_quote >= 0.0 && gross.is_finite();
    if !(amounts && flow.net_quote.abs() <= gross) {
        return Measured::Invalid;
    }
    if gross == 0.0 {
        return Measured::Ready(0.0);
    }
    Measured::Ready(flow.net_quote / gross)
}

/// Freezes one reading as the `multi_level_ofi` piece.
pub fn multi_level_ofi_piece(
    reading: Frozen<BookFlow>,
    settings: &OperationSnapshot,
) -> Result<DirectionPiece, EvidenceError> {
    DirectionPiece::new(
        IDENTITY,
        settings.pieces.multi_level_ofi.scale(),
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

    fn flow(net_quote: f64, added_quote: f64, reduced_quote: f64) -> BookFlow {
        BookFlow {
            net_quote,
            added_quote,
            reduced_quote,
        }
    }

    #[test]
    fn it_keeps_the_piece_invariants() {
        let up = flow(500.0, 600.0, 400.0);
        holds(multi_level_ofi_piece, up, flow(-500.0, 600.0, 400.0));
    }

    #[test]
    fn the_net_share_over_the_saturation_is_the_strength() {
        near(
            strength(multi_level_ofi_piece, flow(400.0, 700.0, 300.0)),
            0.5,
        );
        near(
            strength(multi_level_ofi_piece, flow(-1_000.0, 0.0, 1_000.0)),
            -1.0,
        );
    }

    #[test]
    fn a_quiet_or_balanced_book_is_no_signal() {
        let quiet = flow(0.0, 0.0, 0.0);
        assert_eq!(
            reason(multi_level_ofi_piece, quiet),
            Some(Abstention::NoSignal)
        );
        let balanced = flow(100.0, 500.0, 500.0);
        assert_eq!(
            reason(multi_level_ofi_piece, balanced),
            Some(Abstention::NoSignal)
        );
    }

    #[test]
    fn amounts_that_cannot_be_a_book_change_are_invalid_input() {
        for bad in [
            flow(2.0, 1.0, 0.5),
            flow(0.0, -1.0, 2.0),
            flow(f64::NAN, 1.0, 1.0),
        ] {
            assert_eq!(
                reason(multi_level_ofi_piece, bad),
                Some(Abstention::InputInvalid)
            );
        }
    }
}
