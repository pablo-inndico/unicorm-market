//! Spot against the perpetual over a rung of the horizon ladder.
//!
//! Definition: which of the two markets carried the move of the range and
//! by how much the perpetual moved away from spot while it did.
//! Formula: with `d = (perp / spot - 1) x 10^4` the divergence in basis
//! points, `change = d_after - d_before` over the rung and
//! `v = -change`. The leader is the market with the larger absolute
//! return over the rung.
//! Unit: prices in, basis points out.
//! Source: price discovery between spot and futures, Hasbrouck (1995),
//! "One Security, Many Markets", Journal of Finance 50(4); for the two
//! crypto markets, Alexander, Choi, Park and Sohn (2020), "BitMEX bitcoin
//! derivatives: Price discovery, informational efficiency, and hedging
//! effectiveness", Journal of Futures Markets 40(1).
//! Sign convention, a hypothesis: a move that SPOT led holds and a move
//! the PERPETUAL led alone gives back. Spot ahead on the way up closes or
//! inverts the premium, `change < 0`, and votes up; the perpetual ahead on
//! the way up stretches the premium, `change > 0`, and votes down; the
//! mirror on the way down. The opposite reading, the perpetual discovers
//! the price and spot follows, is this piece with the sign reversed, so
//! the family scoreboard judges both. The short `spot_perp_basis` piece
//! reads the level of the divergence, not its change over the range.
//! Validation: none yet. The scale is a hypothesis parameter from
//! `piece_spot_lead`.
use crate::units::{BasisPoints, PriceQuotePerBase};
use v2_operation_settings::OperationSnapshot;

use super::units;
use super::{DirectionPiece, Frozen, Measured, PieceIdentity};
use crate::{EvidenceError, EvidenceFamily, HorizonRole};

const IDENTITY: PieceIdentity = PieceIdentity {
    name: "spot_lead",
    family: EvidenceFamily::Derivatives,
    role: HorizonRole::Context,
};

/// The midpoint of spot and of the perpetual at the two ends of a window.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpotPerpMove {
    pub spot_before: PriceQuotePerBase,
    pub spot_after: PriceQuotePerBase,
    pub perp_before: PriceQuotePerBase,
    pub perp_after: PriceQuotePerBase,
}

/// The market that moved more over the window.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Leader {
    Spot,
    Perpetual,
}

/// The change of the perpetual-to-spot divergence over the window, in
/// basis points; `None` unless every price is positive and finite.
#[must_use]
pub fn divergence_change_bps(observed: SpotPerpMove) -> Option<BasisPoints> {
    let before = units::change_bps(observed.spot_before, observed.perp_before)?;
    let after = units::change_bps(observed.spot_after, observed.perp_after)?;
    let positive = observed.perp_before > 0.0 && observed.perp_after > 0.0;
    Some(after - before).filter(|change| positive && change.is_finite())
}

/// The market with the larger absolute return over the window; `None`
/// when neither moved more or a price is not usable.
#[must_use]
pub fn leader(observed: SpotPerpMove) -> Option<Leader> {
    let spot = units::change_bps(observed.spot_before, observed.spot_after)?.abs();
    let perp = units::change_bps(observed.perp_before, observed.perp_after)?.abs();
    match spot.partial_cmp(&perp)? {
        std::cmp::Ordering::Greater => Some(Leader::Spot),
        std::cmp::Ordering::Less => Some(Leader::Perpetual),
        std::cmp::Ordering::Equal => None,
    }
}

/// The signed measurement: positive votes up.
fn signed(observed: SpotPerpMove) -> Measured<f64> {
    match divergence_change_bps(observed) {
        Some(change) => Measured::Ready(-change),
        None => Measured::Invalid,
    }
}

/// Freezes one reading as the `spot_lead` piece.
pub fn spot_lead_piece(
    reading: Frozen<SpotPerpMove>,
    settings: &OperationSnapshot,
) -> Result<DirectionPiece, EvidenceError> {
    DirectionPiece::new(
        IDENTITY,
        settings.pieces.spot_lead.scale(),
        reading.then(signed),
        settings,
    )
}

#[cfg(test)]
mod spec {
    use super::*;
    use crate::Abstention;
    use crate::pieces::invariants::{holds, near, reason, strength};

    /// Spot and the perpetual start at 100 and return these basis points.
    fn moved(spot_bps: f64, perp_bps: f64) -> SpotPerpMove {
        SpotPerpMove {
            spot_before: 100.0,
            spot_after: 100.0 * (1.0 + spot_bps / 10_000.0),
            perp_before: 100.0,
            perp_after: 100.0 * (1.0 + perp_bps / 10_000.0),
        }
    }

    #[test]
    fn it_keeps_the_piece_invariants() {
        holds(spot_lead_piece, moved(30.0, 24.0), moved(-30.0, -24.0));
    }

    #[test]
    fn the_change_of_the_divergence_and_the_leader_are_stated() {
        let spot_led = moved(30.0, 27.0);
        let change = divergence_change_bps(spot_led).unwrap();
        assert!((change + 3.0).abs() < 0.02, "{change}");
        assert_eq!(leader(spot_led), Some(Leader::Spot));
        let perp_led = moved(-10.0, -18.0);
        let change = divergence_change_bps(perp_led).unwrap();
        assert!((change + 8.0).abs() < 0.02, "{change}");
        assert_eq!(leader(perp_led), Some(Leader::Perpetual));
        assert_eq!(leader(moved(12.0, 12.0)), None);
    }

    #[test]
    fn a_move_spot_led_votes_with_it_and_one_the_perpetual_led_against_it() {
        // Up 30 with spot 3 ahead: three fifths of the saturation, up.
        let up = strength(spot_lead_piece, moved(30.0, 27.0));
        assert!((up - 0.6).abs() < 0.01, "{up}");
        // Up 30 on the perpetual with spot at 24: against the move.
        near(strength(spot_lead_piece, moved(24.0, 30.0)), -1.0);
        // Down 30 with spot ahead: down; with the perpetual ahead: up.
        near(strength(spot_lead_piece, moved(-30.0, -24.0)), -1.0);
        near(strength(spot_lead_piece, moved(-24.0, -30.0)), 1.0);
    }

    #[test]
    fn markets_that_moved_together_are_no_signal_and_a_bad_price_is_invalid() {
        assert_eq!(
            reason(spot_lead_piece, moved(40.0, 39.5)),
            Some(Abstention::NoSignal)
        );
        let mut bad = moved(1.0, 1.0);
        bad.spot_before = 0.0;
        assert_eq!(reason(spot_lead_piece, bad), Some(Abstention::InputInvalid));
        bad.spot_before = f64::NAN;
        assert_eq!(reason(spot_lead_piece, bad), Some(Abstention::InputInvalid));
    }
}
