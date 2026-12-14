//! The one-hour trend as a directional piece.
//!
//! Definition: the net move of the last hour of one-minute closes in units of
//! its own realized volatility.
//! Formula: `v = Trend::z` of `MarketContext::trend_1h` exactly as
//! `entry-signals::context` computes it; warming up while the hour of bars is
//! not covered.
//! Unit: z-score.
//! Source: time-series momentum, Moskowitz, Ooi and Pedersen (2012), "Time
//! Series Momentum", Journal of Financial Economics 104(2). That result is on
//! monthly horizons; carrying it to one hour is this piece's hypothesis.
//! Hypothesis: a clean move of the last hour continues, so it votes with its
//! sign as context for faster pieces.
//! Validation: none yet. The scale is a hypothesis parameter from
//! `piece_trend`.
use v2_operation_settings::OperationSnapshot;

use super::measure;
use super::{DirectionPiece, Frozen, Measured, PieceIdentity};
use crate::MarketContext;
use crate::{EvidenceError, EvidenceFamily, HorizonRole};

const IDENTITY: PieceIdentity = PieceIdentity {
    name: "trend",
    family: EvidenceFamily::Structure,
    role: HorizonRole::Context,
};

/// The signed measurement: positive votes up.
fn signed(context: MarketContext) -> Measured<f64> {
    match context.trend_1h {
        Some(trend) => measure::finite(trend.z),
        None => Measured::WarmingUp,
    }
}

/// Freezes one reading as the `trend` piece.
pub fn trend_piece(
    reading: Frozen<MarketContext>,
    settings: &OperationSnapshot,
) -> Result<DirectionPiece, EvidenceError> {
    DirectionPiece::new(
        IDENTITY,
        settings.pieces.trend.scale(),
        reading.then(signed),
        settings,
    )
}

#[cfg(test)]
mod spec {
    use super::*;
    use crate::Abstention;
    use crate::pieces::invariants::{holds, reason, strength};

    use crate::Trend;
    use crate::pieces::invariants::near;

    fn hour(z: f64) -> MarketContext {
        let trend = Trend {
            efficiency: 0.5,
            z,
            change_bps: 10.0 * z,
        };
        MarketContext {
            trend_1h: Some(trend),
            ..MarketContext::default()
        }
    }

    #[test]
    fn it_keeps_the_piece_invariants() {
        holds(trend_piece, hour(2.0), hour(-2.0));
    }

    #[test]
    fn the_score_over_the_saturation_is_the_strength() {
        near(strength(trend_piece, hour(1.5)), 0.5);
        near(strength(trend_piece, hour(-9.0)), -1.0);
    }

    #[test]
    fn a_flat_hour_is_no_signal_and_an_uncovered_one_is_warming_up() {
        assert_eq!(reason(trend_piece, hour(0.99)), Some(Abstention::NoSignal));
        let uncovered = MarketContext::default();
        assert_eq!(reason(trend_piece, uncovered), Some(Abstention::WarmingUp));
        assert_eq!(
            reason(trend_piece, hour(f64::NAN)),
            Some(Abstention::InputInvalid)
        );
    }
}
