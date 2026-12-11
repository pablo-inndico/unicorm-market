//! Absorption, ported from V1 (`market-features` absorption heuristic).
//!
//! Definition: one-sided aggressor flow that fails to move the price while
//! the depth it hits holds; the piece votes against the absorbed aggressor.
//! Formula, as in V1: `imb = (buy - sell) / (buy + sell)`; nothing below
//! `min_flow_imbalance`. With buyers leading, `fav = max(mid_bps, 0)` and
//! `ratio = ask_after / ask_before`; with sellers leading, `fav =
//! max(-mid_bps, 0)` and `ratio = bid_after / bid_before`. Nothing when
//! `fav > max_favorable_bps`. `resilience = clamp((ratio - floor) / (1 -
//! floor), 0, 1)`, nothing at zero; `stall = clamp(1 - fav /
//! max_favorable_bps, 0, 1)`; `strength = w_imb x |imb| + w_stall x stall +
//! w_res x resilience`. Absorbed buying votes down, absorbed selling up.
//! Units: base quantities and depths in, basis points for the move, strength
//! in `[0, 1]` out.
//! Source: V1 heuristic, labelled "heuristic" there with a fixed reliability
//! of 0.67. The idea follows Kyle (1985), "Continuous Auctions and Insider
//! Trading", Econometrica 53(6): flow without impact meets resting liquidity.
//! Honest status: the weights 0.50/0.25/0.25, the 0.20 gate, the 2 bps limit
//! and the 0.70 floor are V1 constants without a derivation. They are keys of
//! `piece_absorption` and nothing here is validated.
use crate::units::{BaseQuantity, PriceQuotePerBase};
use v2_operation_settings::{AbsorptionPieceSettings, OperationSnapshot};

use super::{DepthChange, measure, units};
use super::{DirectionPiece, Frozen, Measured, PieceIdentity};
use crate::{EvidenceError, EvidenceFamily, HorizonRole};

const IDENTITY: PieceIdentity = PieceIdentity {
    name: "absorption",
    family: EvidenceFamily::OrderFlow,
    role: HorizonRole::Timing,
};

/// Aggressor flow, the midpoint and the depth around one window.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AbsorptionWindow {
    pub buy_base: BaseQuantity,
    pub sell_base: BaseQuantity,
    pub mid_before: PriceQuotePerBase,
    pub mid_after: PriceQuotePerBase,
    pub depth: DepthChange,
}

/// The signed measurement: positive votes up.
fn signed(window: AbsorptionWindow, keys: &AbsorptionPieceSettings) -> Measured<f64> {
    let Measured::Ready(imbalance) = measure::imbalance(window.buy_base, window.sell_base) else {
        return Measured::Invalid;
    };
    let Some(mid_bps) = units::change_bps(window.mid_before, window.mid_after) else {
        return Measured::Invalid;
    };
    if !window.depth.is_valid() {
        return Measured::Invalid;
    }
    if imbalance.abs() < keys.min_flow_imbalance {
        return Measured::Ready(0.0);
    }
    let buying = imbalance > 0.0;
    let depth = window.depth;
    let (favorable_bps, before, after) = if buying {
        (mid_bps, depth.ask_before_base, depth.ask_after_base)
    } else {
        (-mid_bps, depth.bid_before_base, depth.bid_after_base)
    };
    let favorable_bps = favorable_bps.max(0.0);
    if before <= 0.0 || favorable_bps > keys.max_favorable_bps {
        return Measured::Ready(0.0);
    }
    let floor = keys.resilience_floor;
    let resilience = measure::unit((after / before - floor) / (1.0 - floor));
    if resilience <= 0.0 {
        return Measured::Ready(0.0);
    }
    let stall = measure::unit(1.0 - favorable_bps / keys.max_favorable_bps);
    let strength = keys.imbalance_weight * imbalance.abs()
        + keys.stall_weight * stall
        + keys.resilience_weight * resilience;
    Measured::Ready(if buying { -strength } else { strength })
}

/// Freezes one reading as the `absorption` piece.
pub fn absorption_piece(
    reading: Frozen<AbsorptionWindow>,
    settings: &OperationSnapshot,
) -> Result<DirectionPiece, EvidenceError> {
    DirectionPiece::new(
        IDENTITY,
        settings.pieces.absorption.scale(),
        reading.then(|window| signed(window, &settings.pieces.absorption)),
        settings,
    )
}

#[cfg(test)]
mod spec {
    use super::*;
    use crate::Abstention;
    use crate::pieces::invariants::{holds, reason, strength};

    use crate::pieces::invariants::near;

    /// The V1 reference case: buyers lead, the ask grows, the price stalls.
    fn absorbed_buying() -> AbsorptionWindow {
        AbsorptionWindow {
            buy_base: 18.0,
            sell_base: 2.0,
            mid_before: 100.0,
            mid_after: 100.01,
            depth: DepthChange {
                bid_before_base: 10.0,
                bid_after_base: 9.0,
                ask_before_base: 10.0,
                ask_after_base: 10.5,
            },
        }
    }

    fn absorbed_selling() -> AbsorptionWindow {
        let buying = absorbed_buying();
        AbsorptionWindow {
            buy_base: buying.sell_base,
            sell_base: buying.buy_base,
            mid_before: 100.0,
            mid_after: 99.99,
            depth: buying.depth.mirrored(),
        }
    }

    #[test]
    fn it_keeps_the_piece_invariants() {
        holds(absorption_piece, absorbed_selling(), absorbed_buying());
    }

    #[test]
    fn absorbed_buying_votes_down_with_the_v1_strength() {
        // 0.50 x 0.8 + 0.25 x (1 - 1/2) + 0.25 x 1 = 0.775
        near(strength(absorption_piece, absorbed_buying()), -0.775);
    }

    #[test]
    fn balanced_flow_a_moving_price_or_a_thinning_book_is_no_signal() {
        let balanced = AbsorptionWindow {
            buy_base: 11.0,
            sell_base: 9.0,
            ..absorbed_buying()
        };
        let moving = AbsorptionWindow {
            mid_after: 100.03,
            ..absorbed_buying()
        };
        let mut thinning = absorbed_buying();
        thinning.depth.ask_after_base = 7.0;
        for window in [balanced, moving, thinning] {
            assert_eq!(reason(absorption_piece, window), Some(Abstention::NoSignal));
        }
    }

    #[test]
    fn a_window_without_a_price_or_with_negative_amounts_is_invalid_input() {
        let no_price = AbsorptionWindow {
            mid_before: 0.0,
            ..absorbed_buying()
        };
        let negative = AbsorptionWindow {
            sell_base: -2.0,
            ..absorbed_buying()
        };
        for window in [no_price, negative] {
            assert_eq!(
                reason(absorption_piece, window),
                Some(Abstention::InputInvalid)
            );
        }
    }
}
