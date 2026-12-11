//! The V1 composite direction, ported as one more piece.
//!
//! Definition: the reliability-weighted mean of the signed strengths of
//! several sources.
//! Formula, as in V1: `v = sum(r_i x s_i) / sum(r_i)`, with a source whose
//! `|s_i|` is inside the dead band counted as zero. V1 called the result
//! long at `v >= 0.2` and short at `v <= -0.2`; that bias gate is the
//! threshold of this piece.
//! Units: signed strengths in `[-1, 1]`, reliabilities in `[0, 1]`, ratio in
//! `[-1, 1]` out.
//! Honest status: in V1 every reliability was a constant written by hand
//! (0.62 to 0.74) and all thirteen sources had weight 1.0, so the composite
//! was a hand-weighted vote. This port takes the reliabilities as input and
//! carries none of its own; it exists to reproduce and measure V1, not as
//! the fusion of V2, which belongs to the horizon ladder and to reliabilities
//! measured by the direction scoreboard. V1's freshness and probabilistic
//! adjustments and its conflict invalidation are not ported. Nothing is
//! validated.
use crate::units::{Fraction, Ratio};
use v2_operation_settings::{CompositeV1PieceSettings, OperationSnapshot};

use super::{DirectionPiece, Frozen, Measured, PieceIdentity};
use crate::{EvidenceError, EvidenceFamily, HorizonRole};

const IDENTITY: PieceIdentity = PieceIdentity {
    name: "composite_v1",
    family: EvidenceFamily::Regime,
    role: HorizonRole::Context,
};

/// One source of the composite: its signed strength and its reliability.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SourceVote {
    pub signed_strength: Ratio,
    pub reliability: Fraction,
}

/// The signed measurement: positive votes up.
fn signed(sources: Vec<SourceVote>, keys: &CompositeV1PieceSettings) -> Measured<f64> {
    let (mut weighted, mut weight) = (0.0, 0.0);
    for source in &sources {
        let valid =
            source.signed_strength.abs() <= 1.0 && (0.0..=1.0).contains(&source.reliability);
        if !valid {
            return Measured::Invalid;
        }
        weight += source.reliability;
        if source.signed_strength.abs() >= keys.dead_band {
            weighted += source.reliability * source.signed_strength;
        }
    }
    if weight == 0.0 {
        return Measured::WarmingUp;
    }
    Measured::Ready(weighted / weight)
}

/// Freezes one reading as the `composite_v1` piece.
pub fn composite_v1_piece(
    reading: Frozen<Vec<SourceVote>>,
    settings: &OperationSnapshot,
) -> Result<DirectionPiece, EvidenceError> {
    DirectionPiece::new(
        IDENTITY,
        settings.pieces.composite_v1.scale(),
        reading.then(|sources| signed(sources, &settings.pieces.composite_v1)),
        settings,
    )
}

#[cfg(test)]
mod spec {
    use super::*;
    use crate::Abstention;
    use crate::pieces::invariants::{holds, reason, strength};

    use crate::pieces::invariants::near;

    fn vote(signed_strength: f64, reliability: f64) -> SourceVote {
        SourceVote {
            signed_strength,
            reliability,
        }
    }

    #[test]
    fn it_keeps_the_piece_invariants() {
        let up = vec![vote(0.8, 0.7), vote(0.4, 0.6), vote(-0.1, 0.2)];
        let down = up
            .iter()
            .map(|v| vote(-v.signed_strength, v.reliability))
            .collect();
        holds(composite_v1_piece, up, down);
    }

    #[test]
    fn the_reliability_weighted_mean_is_the_strength() {
        // (0.5 x 0.8 + 0.5 x 0.2) / 1.0 = 0.5
        near(
            strength(composite_v1_piece, vec![vote(0.8, 0.5), vote(0.2, 0.5)]),
            0.5,
        );
    }

    #[test]
    fn a_source_inside_the_dead_band_counts_as_zero_but_keeps_its_weight() {
        // 0.5 x 0.8 / (0.5 + 0.5) = 0.4
        near(
            strength(composite_v1_piece, vec![vote(0.8, 0.5), vote(0.04, 0.5)]),
            0.4,
        );
    }

    #[test]
    fn disagreement_is_no_signal_no_source_warms_up_and_a_bad_source_is_invalid() {
        let split = vec![vote(0.8, 0.5), vote(-0.6, 0.5)];
        assert_eq!(
            reason(composite_v1_piece, split),
            Some(Abstention::NoSignal)
        );
        assert_eq!(
            reason(composite_v1_piece, Vec::new()),
            Some(Abstention::WarmingUp)
        );
        let unweighted = vec![vote(0.8, 0.0)];
        assert_eq!(
            reason(composite_v1_piece, unweighted),
            Some(Abstention::WarmingUp)
        );
        let bad = vec![vote(1.2, 0.5)];
        assert_eq!(
            reason(composite_v1_piece, bad),
            Some(Abstention::InputInvalid)
        );
    }
}
