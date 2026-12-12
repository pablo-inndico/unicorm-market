//! Open-interest delta regime, ported from V1.
//!
//! Definition: the joint reading of the change of open interest and of the
//! price between two observations.
//! Formula, as in V1: `r = oi_after / oi_before - 1`, `p_bps` the price
//! change; nothing when `|r| < min_oi_change` or `|p_bps| < min_price_bps`.
//! Regimes: rising interest with rising price is a long build-up, with
//! falling price a short build-up; falling interest with rising price is
//! short covering, with falling price a long liquidation. `strength = w_oi x
//! clamp(|r| / oi_scale) + w_p x clamp(|p_bps| / price_scale)`.
//! Units: contracts or base units of open interest, prices in, strength in
//! `[0, 1]` out.
//! Source: V1 formula. The four regimes are the textbook reading of price
//! and open interest, for example Bessembinder and Seguin (1993), Journal of
//! Financial and Quantitative Analysis 28(1).
//! Honest status: V1 voted long for build-up and covering alike and short for
//! the other two, so the side is always the sign of the price change and the
//! regime changes only the label. V1 gave fixed reliabilities of 0.74 to
//! build-ups and 0.62 to the rest; those are not carried here. The scales
//! 0.02 and 12 bps and the weights 0.65/0.35 are V1 constants without a
//! derivation, kept as keys of `piece_oi_delta_regime`. Nothing is validated.
//! Its side is the sign of the price change by construction, so it sits in
//! the price-trend family (`Structure`) and can never count as a family of
//! its own.
use crate::units::{BaseQuantity, PriceQuotePerBase};
use v2_operation_settings::{OiDeltaRegimePieceSettings, OperationSnapshot};

use super::{DirectionPiece, Frozen, Measured, PieceIdentity};
use super::{measure, units};
use crate::{EvidenceError, EvidenceFamily, HorizonRole};

const IDENTITY: PieceIdentity = PieceIdentity {
    name: "oi_delta_regime",
    family: EvidenceFamily::Structure,
    role: HorizonRole::Context,
};

/// Open interest and price at two consecutive observations.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OiMove {
    pub oi_before: BaseQuantity,
    pub oi_after: BaseQuantity,
    pub price_before: PriceQuotePerBase,
    pub price_after: PriceQuotePerBase,
}

/// The textbook label of a joint move of open interest and price.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum OiRegime {
    LongBuildUp,
    ShortBuildUp,
    ShortCovering,
    LongLiquidation,
}

/// The regime of a relative open-interest change and a price change in
/// basis points; `None` below either gate.
pub fn oi_regime(
    oi_change: f64,
    price_bps: f64,
    keys: &OiDeltaRegimePieceSettings,
) -> Option<OiRegime> {
    if oi_change.abs() < keys.min_oi_change || price_bps.abs() < keys.min_price_bps {
        return None;
    }
    Some(match (oi_change > 0.0, price_bps > 0.0) {
        (true, true) => OiRegime::LongBuildUp,
        (true, false) => OiRegime::ShortBuildUp,
        (false, true) => OiRegime::ShortCovering,
        (false, false) => OiRegime::LongLiquidation,
    })
}

/// The signed measurement: positive votes up.
fn signed(observed: OiMove, keys: &OiDeltaRegimePieceSettings) -> Measured<f64> {
    let change = units::relative_change(observed.oi_before, observed.oi_after);
    let price = units::change_bps(observed.price_before, observed.price_after);
    let (Some(oi_change), Some(price_bps)) = (change, price) else {
        return Measured::Invalid;
    };
    if oi_regime(oi_change, price_bps, keys).is_none() {
        return Measured::Ready(0.0);
    }
    let strength = keys.oi_weight * measure::unit(oi_change.abs() / keys.oi_scale)
        + keys.price_weight * measure::unit(price_bps.abs() / keys.price_scale_bps);
    Measured::Ready(price_bps.signum() * strength)
}

/// Freezes one reading as the `oi_delta_regime` piece.
pub fn oi_delta_regime_piece(
    reading: Frozen<OiMove>,
    settings: &OperationSnapshot,
) -> Result<DirectionPiece, EvidenceError> {
    DirectionPiece::new(
        IDENTITY,
        settings.pieces.oi_delta_regime.scale(),
        reading.then(|observed| signed(observed, &settings.pieces.oi_delta_regime)),
        settings,
    )
}

#[cfg(test)]
mod spec {
    use super::*;
    use crate::Abstention;
    use crate::pieces::invariants::{holds, reason, strength};

    use crate::pieces::invariants::near;

    fn observed(oi_after: f64, price_after: f64) -> OiMove {
        OiMove {
            oi_before: 1_000.0,
            oi_after,
            price_before: 100.0,
            price_after,
        }
    }

    #[test]
    fn it_keeps_the_piece_invariants() {
        holds(
            oi_delta_regime_piece,
            observed(1_015.0, 100.2),
            observed(1_015.0, 99.8),
        );
    }

    #[test]
    fn the_v1_strength_blends_the_two_changes() {
        // 0.65 x (0.015 / 0.02) + 0.35 x 1 = 0.8375
        near(
            strength(oi_delta_regime_piece, observed(1_015.0, 100.2)),
            0.8375,
        );
        near(
            strength(oi_delta_regime_piece, observed(985.0, 99.8)),
            -0.8375,
        );
    }

    #[test]
    fn the_four_regimes_are_named_and_the_side_is_always_the_price() {
        let keys = OiDeltaRegimePieceSettings::default();
        assert_eq!(oi_regime(0.02, 12.0, &keys), Some(OiRegime::LongBuildUp));
        assert_eq!(oi_regime(0.02, -12.0, &keys), Some(OiRegime::ShortBuildUp));
        assert_eq!(oi_regime(-0.02, 12.0, &keys), Some(OiRegime::ShortCovering));
        assert_eq!(
            oi_regime(-0.02, -12.0, &keys),
            Some(OiRegime::LongLiquidation)
        );
        assert!(strength(oi_delta_regime_piece, observed(985.0, 100.2)) > 0.0);
    }

    #[test]
    fn a_change_below_either_gate_is_no_signal_and_no_interest_is_invalid() {
        let still_interest = observed(1_002.0, 100.2);
        assert_eq!(
            reason(oi_delta_regime_piece, still_interest),
            Some(Abstention::NoSignal)
        );
        let still_price = observed(1_015.0, 100.0);
        assert_eq!(
            reason(oi_delta_regime_piece, still_price),
            Some(Abstention::NoSignal)
        );
        let none = OiMove {
            oi_before: 0.0,
            ..observed(1.0, 100.2)
        };
        assert_eq!(
            reason(oi_delta_regime_piece, none),
            Some(Abstention::InputInvalid)
        );
    }
}
