//! Shock detection, ported from V1 (governance "Heuristic", no V1 tests).
//!
//! Definition: a sudden deterioration of the market, scored from the spread,
//! the price move, a flip of the pressure and the depth withdrawn, and
//! assigned to the side the direction signal points at.
//! Formula, as in V1: `withdrawn = clamp(max(before - after, 0) / max(before,
//! depth_floor), 0, 3)`; `severity = w_s x clamp(spread / s_scale) + w_p x
//! clamp(|price| / p_scale) + w_f x flip + w_w x clamp(withdrawn x gain)`,
//! each clamp to `[0, 1]`. The side is the sign of `direction_signal` outside
//! its dead band; V1 emitted no shock below a severity of 0.35, which is the
//! threshold of this piece.
//! Units: basis points, base depth, a ratio for the direction signal;
//! severity in `[0, 1]` out.
//! Honest status: `spread_excess_bps` is what V1 called `spread_jump_bps`,
//! computed there as `max(spread - 2 x |filtered pressure|, 0)`, a level and
//! not a jump, mixing basis points with a ratio. The depth floor of 1.0 is in
//! base units and so depends on the asset. V1 has no separate detector for
//! shocks on sells: a sell shock is this same severity with a negative
//! direction signal, and that is all this piece claims. The weights
//! 0.3/0.2/0.3/0.2 and the scales 6 and 8 bps are V1 constants without a
//! derivation, kept as keys of `piece_shock`. Nothing is validated.
use crate::units::{BaseQuantity, BasisPoints, Ratio};
use v2_operation_settings::{OperationSnapshot, ShockPieceSettings};

use super::measure;
use super::{DirectionPiece, Frozen, Measured, PieceIdentity};
use crate::{EvidenceError, EvidenceFamily, HorizonRole};

const IDENTITY: PieceIdentity = PieceIdentity {
    name: "shock",
    family: EvidenceFamily::Excitation,
    role: HorizonRole::Risk,
};

/// What V1's shock detector read at one event.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShockReading {
    pub price_change_bps: BasisPoints,
    /// Spread beyond what V1 allowed for the filtered pressure; a level.
    pub spread_excess_bps: BasisPoints,
    /// Whether the pressure changed sign at this event.
    pub pressure_flip: bool,
    pub depth_before_base: BaseQuantity,
    pub depth_after_base: BaseQuantity,
    /// V1 direction signal, a ratio in `[-1, 1]`.
    pub direction_signal: Ratio,
}

/// The signed measurement: positive votes up.
fn signed(shock: ShockReading, keys: &ShockPieceSettings) -> Measured<f64> {
    let numbers = [
        shock.price_change_bps,
        shock.spread_excess_bps,
        shock.depth_before_base,
        shock.depth_after_base,
    ];
    let positive = shock.spread_excess_bps >= 0.0
        && shock.depth_before_base >= 0.0
        && shock.depth_after_base >= 0.0;
    if !(numbers.iter().all(|n| n.is_finite()) && positive) {
        return Measured::Invalid;
    }
    let Measured::Ready(direction) = measure::ratio(shock.direction_signal) else {
        return Measured::Invalid;
    };
    if direction.abs() < keys.direction_dead_band || direction == 0.0 {
        return Measured::Ready(0.0);
    }
    let lost = (shock.depth_before_base - shock.depth_after_base).max(0.0);
    let withdrawn = (lost / shock.depth_before_base.max(keys.depth_floor_base)).clamp(0.0, 3.0);
    let flip = if shock.pressure_flip { 1.0 } else { 0.0 };
    let severity = keys.spread_weight
        * measure::unit(shock.spread_excess_bps / keys.spread_scale_bps)
        + keys.price_weight * measure::unit(shock.price_change_bps.abs() / keys.price_scale_bps)
        + keys.flip_weight * flip
        + keys.withdrawal_weight * measure::unit(withdrawn * keys.withdrawal_gain);
    Measured::Ready(direction.signum() * severity)
}

/// Freezes one reading as the `shock` piece.
pub fn shock_piece(
    reading: Frozen<ShockReading>,
    settings: &OperationSnapshot,
) -> Result<DirectionPiece, EvidenceError> {
    DirectionPiece::new(
        IDENTITY,
        settings.pieces.shock.scale(),
        reading.then(|shock| signed(shock, &settings.pieces.shock)),
        settings,
    )
}

#[cfg(test)]
mod spec {
    use super::*;
    use crate::Abstention;
    use crate::pieces::invariants::{holds, reason, strength};

    use crate::pieces::invariants::near;

    fn shock(direction_signal: f64) -> ShockReading {
        ShockReading {
            price_change_bps: 4.0 * direction_signal.signum(),
            spread_excess_bps: 3.0,
            pressure_flip: true,
            depth_before_base: 10.0,
            depth_after_base: 9.0,
            direction_signal,
        }
    }

    #[test]
    fn it_keeps_the_piece_invariants() {
        holds(shock_piece, shock(0.5), shock(-0.5));
    }

    #[test]
    fn a_shock_on_sells_is_the_same_severity_with_a_negative_direction() {
        // 0.3 x 3/6 + 0.2 x 4/8 + 0.3 x 1 + 0.2 x (0.1 x 2.5) = 0.6
        near(strength(shock_piece, shock(-0.5)), -0.6);
        let full = ShockReading {
            spread_excess_bps: 60.0,
            depth_after_base: 0.0,
            ..shock(-1.0)
        };
        near(
            strength(
                shock_piece,
                ShockReading {
                    price_change_bps: -80.0,
                    ..full
                },
            ),
            -1.0,
        );
    }

    #[test]
    fn a_mild_deterioration_or_a_shock_without_a_side_is_no_signal() {
        let mild = ShockReading {
            pressure_flip: false,
            ..shock(0.5)
        };
        assert_eq!(reason(shock_piece, mild), Some(Abstention::NoSignal));
        assert_eq!(reason(shock_piece, shock(0.04)), Some(Abstention::NoSignal));
    }

    #[test]
    fn a_negative_spread_or_a_direction_outside_a_ratio_is_invalid_input() {
        let negative = ShockReading {
            spread_excess_bps: -1.0,
            ..shock(0.5)
        };
        assert_eq!(
            reason(shock_piece, negative),
            Some(Abstention::InputInvalid)
        );
        assert_eq!(
            reason(shock_piece, shock(1.5)),
            Some(Abstention::InputInvalid)
        );
    }
}
