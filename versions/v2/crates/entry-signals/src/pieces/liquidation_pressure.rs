//! Liquidations over a rung of the horizon ladder as a directional piece.
//!
//! Definition: how much of what traded over the rung was forced, and on
//! which side.
//! Formula: `v = (buy_quote - sell_quote) / traded_quote`, the signed
//! notional of the liquidation orders of the rung by order side against
//! the aggressor volume of the same rung. A buy liquidation closes a short
//! position.
//! Unit: quote amounts in, ratio out.
//! Source: forced closures feed the move that caused them, Brunnermeier and
//! Pedersen (2009), "Market Liquidity and Funding Liquidity", Review of
//! Financial Studies 22(6).
//! Sign convention, a hypothesis: CONTINUATION. Forced buying over the
//! range votes up, forced selling down, because the positions still
//! standing against the move are the fuel of its next leg. The opposite
//! reading, EXHAUSTION, says the cascade spent that fuel and marks the
//! end; it is exactly this piece with the sign reversed, so the family
//! scoreboard of this piece judges both: a hit rate under one half over a
//! sufficient sample is evidence for exhaustion.
//! Limitation: the venue publishes at most one liquidation per symbol per
//! second, so the notional is a sample of the total, not the total.
//! Validation: none yet. The scale is a hypothesis parameter from
//! `piece_liquidation_pressure`.
use crate::units::QuoteAmount;
use v2_operation_settings::OperationSnapshot;

use super::measure;
use super::{DirectionPiece, Frozen, Measured, PieceIdentity};
use crate::{EvidenceError, EvidenceFamily, HorizonRole};

const IDENTITY: PieceIdentity = PieceIdentity {
    name: "liquidation_pressure",
    family: EvidenceFamily::ForcedFlow,
    role: HorizonRole::Context,
};

/// Liquidated notional by order side and the aggressor volume of the
/// same window.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ForcedOverRange {
    pub buy_quote: QuoteAmount,
    pub sell_quote: QuoteAmount,
    pub traded_quote: QuoteAmount,
}

/// The signed measurement: positive votes up.
fn signed(forced: ForcedOverRange) -> Measured<f64> {
    let ForcedOverRange {
        buy_quote,
        sell_quote,
        traded_quote,
    } = forced;
    if !(buy_quote >= 0.0 && sell_quote >= 0.0 && traded_quote >= 0.0) {
        return Measured::Invalid;
    }
    if traded_quote == 0.0 {
        return Measured::Ready(0.0);
    }
    measure::finite((buy_quote - sell_quote) / traded_quote)
}

/// Freezes one reading as the `liquidation_pressure` piece.
pub fn liquidation_pressure_piece(
    reading: Frozen<ForcedOverRange>,
    settings: &OperationSnapshot,
) -> Result<DirectionPiece, EvidenceError> {
    DirectionPiece::new(
        IDENTITY,
        settings.pieces.liquidation_pressure.scale(),
        reading.then(signed),
        settings,
    )
}

#[cfg(test)]
mod spec {
    use super::*;
    use crate::Abstention;
    use crate::pieces::invariants::{holds, near, reason, strength};

    fn forced(buy_quote: f64, sell_quote: f64, traded_quote: f64) -> ForcedOverRange {
        ForcedOverRange {
            buy_quote,
            sell_quote,
            traded_quote,
        }
    }

    #[test]
    fn it_keeps_the_piece_invariants() {
        let up = forced(900_000.0, 100_000.0, 100_000_000.0);
        let down = forced(100_000.0, 900_000.0, 100_000_000.0);
        holds(liquidation_pressure_piece, up, down);
    }

    #[test]
    fn the_strength_is_the_forced_share_of_the_traded_volume() {
        // One per cent net forced buying, half of the saturation.
        let half = forced(1_100_000.0, 100_000.0, 100_000_000.0);
        near(strength(liquidation_pressure_piece, half), 0.5);
        let full = forced(0.0, 5_000_000.0, 100_000_000.0);
        near(strength(liquidation_pressure_piece, full), -1.0);
    }

    #[test]
    fn little_forced_flow_two_sided_flow_or_no_volume_is_no_signal() {
        for quiet in [
            forced(0.0, 0.0, 100_000_000.0),
            forced(150_000.0, 0.0, 100_000_000.0),
            forced(3_000_000.0, 2_900_000.0, 100_000_000.0),
            forced(50_000.0, 0.0, 0.0),
        ] {
            assert_eq!(
                reason(liquidation_pressure_piece, quiet),
                Some(Abstention::NoSignal),
                "{quiet:?}"
            );
        }
    }

    #[test]
    fn a_negative_or_non_finite_amount_is_invalid_input() {
        for bad in [
            forced(-1.0, 5.0, 100.0),
            forced(1.0, 5.0, -100.0),
            forced(f64::NAN, 5.0, 100.0),
        ] {
            assert_eq!(
                reason(liquidation_pressure_piece, bad),
                Some(Abstention::InputInvalid)
            );
        }
    }
}
