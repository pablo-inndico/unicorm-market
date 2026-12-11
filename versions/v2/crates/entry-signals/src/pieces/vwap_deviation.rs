//! Deviation from the VWAP as a directional piece.
//!
//! Definition: how far the midpoint stands from the volume-weighted average
//! price of the context window.
//! Formula: `v = (mid / vwap - 1) x 10^4`, the `vwap_deviation_bps` of
//! `MarketContext` exactly as `entry-signals::context` computes it; warming
//! up while no volume is covered.
//! Unit: basis points.
//! Source: VWAP as the execution benchmark, Berkowitz, Logue and Noser
//! (1988), "The Total Cost of Transactions on the NYSE", Journal of Finance
//! 43(1). The directional reading is not from that paper.
//! Hypothesis: a price above its VWAP is held there by net buying and votes
//! up; below, down. Mean reversion to the VWAP is the opposite and equally
//! plausible reading; only the direction scoreboard can settle the sign.
//! Validation: none yet. The scale is a hypothesis parameter from
//! `piece_vwap_deviation`.
use v2_operation_settings::OperationSnapshot;

use super::measure;
use super::{DirectionPiece, Frozen, Measured, PieceIdentity};
use crate::MarketContext;
use crate::{EvidenceError, EvidenceFamily, HorizonRole};

const IDENTITY: PieceIdentity = PieceIdentity {
    name: "vwap_deviation",
    family: EvidenceFamily::Structure,
    role: HorizonRole::Context,
};

/// The signed measurement: positive votes up.
fn signed(context: MarketContext) -> Measured<f64> {
    match context.vwap_deviation_bps {
        Some(deviation_bps) => measure::finite(deviation_bps),
        None => Measured::WarmingUp,
    }
}

/// Freezes one reading as the `vwap_deviation` piece.
pub fn vwap_deviation_piece(
    reading: Frozen<MarketContext>,
    settings: &OperationSnapshot,
) -> Result<DirectionPiece, EvidenceError> {
    DirectionPiece::new(
        IDENTITY,
        settings.pieces.vwap_deviation.scale(),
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

    fn away(deviation_bps: f64) -> MarketContext {
        MarketContext {
            vwap_deviation_bps: Some(deviation_bps),
            ..MarketContext::default()
        }
    }

    #[test]
    fn it_keeps_the_piece_invariants() {
        holds(vwap_deviation_piece, away(40.0), away(-40.0));
    }

    #[test]
    fn the_deviation_over_the_saturation_is_the_strength() {
        near(strength(vwap_deviation_piece, away(25.0)), 0.25);
        near(strength(vwap_deviation_piece, away(-400.0)), -1.0);
    }

    #[test]
    fn a_price_at_its_vwap_is_no_signal_and_no_volume_is_warming_up() {
        assert_eq!(
            reason(vwap_deviation_piece, away(9.9)),
            Some(Abstention::NoSignal)
        );
        let empty = MarketContext::default();
        assert_eq!(
            reason(vwap_deviation_piece, empty),
            Some(Abstention::WarmingUp)
        );
        let broken = away(f64::INFINITY);
        assert_eq!(
            reason(vwap_deviation_piece, broken),
            Some(Abstention::InputInvalid)
        );
    }
}
