//! Liquidation imbalance as a directional piece.
//!
//! Definition: which side the forced orders of the window were on.
//! Formula: `v = (buy_quote - sell_quote) / (buy_quote + sell_quote)` over
//! the notional of liquidation orders by order side; a buy liquidation closes
//! a short position.
//! Unit: quote amounts in, ratio in `[-1, 1]` out.
//! Source: forced closures feed the move that caused them, Brunnermeier and
//! Pedersen (2009), "Market Liquidity and Funding Liquidity", Review of
//! Financial Studies 22(6).
//! Hypothesis: forced buying pushes the price up while it lasts, forced
//! selling down. The exhaustion reading, a cascade that marks the end of the
//! move, is the opposite and equally plausible.
//! Limitation: the venue publishes at most one liquidation per symbol per
//! second, so the amounts are a sample, not the total.
//! Validation: none yet. The scale is a hypothesis parameter from
//! `piece_liquidation_imbalance`.
use crate::units::QuoteAmount;
use v2_operation_settings::OperationSnapshot;

use super::measure;
use super::{DirectionPiece, Frozen, Measured, PieceIdentity};
use crate::{EvidenceError, EvidenceFamily, HorizonRole};

const IDENTITY: PieceIdentity = PieceIdentity {
    name: "liquidation_imbalance",
    family: EvidenceFamily::ForcedFlow,
    role: HorizonRole::Risk,
};

/// Notional of the liquidation orders of the window, by order side.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LiquidatedNotional {
    pub buy_quote: QuoteAmount,
    pub sell_quote: QuoteAmount,
}

/// The signed measurement: positive votes up.
fn signed(forced: LiquidatedNotional) -> Measured<f64> {
    measure::imbalance(forced.buy_quote, forced.sell_quote)
}

/// Freezes one reading as the `liquidation_imbalance` piece.
pub fn liquidation_imbalance_piece(
    reading: Frozen<LiquidatedNotional>,
    settings: &OperationSnapshot,
) -> Result<DirectionPiece, EvidenceError> {
    DirectionPiece::new(
        IDENTITY,
        settings.pieces.liquidation_imbalance.scale(),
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

    fn forced(buy_quote: f64, sell_quote: f64) -> LiquidatedNotional {
        LiquidatedNotional {
            buy_quote,
            sell_quote,
        }
    }

    #[test]
    fn it_keeps_the_piece_invariants() {
        let up = forced(9_000.0, 1_000.0);
        holds(liquidation_imbalance_piece, up, forced(1_000.0, 9_000.0));
    }

    #[test]
    fn the_imbalance_is_the_strength() {
        near(
            strength(liquidation_imbalance_piece, forced(3_000.0, 1_000.0)),
            0.5,
        );
        near(
            strength(liquidation_imbalance_piece, forced(0.0, 50.0)),
            -1.0,
        );
    }

    #[test]
    fn no_liquidations_or_two_sided_ones_are_no_signal() {
        let none = forced(0.0, 0.0);
        assert_eq!(
            reason(liquidation_imbalance_piece, none),
            Some(Abstention::NoSignal)
        );
        let both = forced(600.0, 400.0);
        assert_eq!(
            reason(liquidation_imbalance_piece, both),
            Some(Abstention::NoSignal)
        );
    }

    #[test]
    fn a_negative_or_non_finite_amount_is_invalid_input() {
        for bad in [forced(-1.0, 5.0), forced(f64::NAN, 5.0)] {
            assert_eq!(
                reason(liquidation_imbalance_piece, bad),
                Some(Abstention::InputInvalid)
            );
        }
    }
}
