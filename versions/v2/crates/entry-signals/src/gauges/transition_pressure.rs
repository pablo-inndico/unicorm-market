//! Transition pressure, ported from V1 (`market-state` feature-wave overlay).
//!
//! Definition: three scores of what the current move is likely doing:
//! continuing, exhausting or failing.
//! Formula, as in V1: `alignment = clamp(response_bps x side / scale, -1,
//! 1)` with the response being the last trade against the midpoint, and
//! `aligned = max(alignment, 0)`, `adverse = max(-alignment, 0)`.
//! `continuation = w x persistence + w x (1 - fragility) + w x aligned`;
//! `exhaustion = w x fragility + w x (1 - persistence) + w x (1 -
//! aligned)`; `failed_move = w x fragility + w x (1 - persistence) + w x
//! adverse`; each clamped to `[0, 1]`. The dominant target is the largest,
//! continuation winning ties, then exhaustion.
//! Units: fractions in `[0, 1]` and basis points in, fractions out.
//! Honest status: the nine weights (0.50/0.25/0.25, 0.45/0.35/0.20,
//! 0.40/0.20/0.40) and the 2 bps scale are V1 constants without a
//! derivation, kept as keys of `gauge_transition_pressure`. The scores are
//! not probabilities although V1 typed them so. They have no side of their
//! own, so this is a gauge and not a piece. Nothing is validated.
use crate::units::{BasisPoints, Fraction};
use v2_operation_settings::TransitionPressureGaugeSettings;

use crate::Direction;
use crate::pieces::Measured;

/// What the gauge reads at one observation.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TransitionReading {
    /// Strength of the signed-flow persistence, a fraction.
    pub persistence: Fraction,
    /// Book fragility, a fraction.
    pub fragility: Fraction,
    /// Last trade price against the midpoint, in basis points.
    pub trade_response_bps: BasisPoints,
    /// Side of the current move; `None` when there is none.
    pub bias: Option<Direction>,
}

/// The three scores, each in `[0, 1]`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TransitionPressure {
    pub continuation: Fraction,
    pub exhaustion: Fraction,
    pub failed_move: Fraction,
}

/// What the move is most likely doing.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TransitionTarget {
    Continuation,
    Exhaustion,
    FailedMove,
}

impl TransitionPressure {
    /// The largest score; `None` when all are zero.
    #[must_use]
    pub fn dominant(&self) -> Option<TransitionTarget> {
        let (c, e, f) = (self.continuation, self.exhaustion, self.failed_move);
        if c >= e && c >= f && c > 0.0 {
            Some(TransitionTarget::Continuation)
        } else if e >= f && e > 0.0 {
            Some(TransitionTarget::Exhaustion)
        } else if f > 0.0 {
            Some(TransitionTarget::FailedMove)
        } else {
            None
        }
    }
}

/// The scores of `reading`.
pub fn transition_pressure(
    reading: TransitionReading,
    keys: &TransitionPressureGaugeSettings,
) -> Measured<TransitionPressure> {
    let fraction = |value: f64| (0.0..=1.0).contains(&value);
    let usable = fraction(reading.persistence)
        && fraction(reading.fragility)
        && reading.trade_response_bps.is_finite();
    if !usable {
        return Measured::Invalid;
    }
    let side = reading.bias.map_or(0.0, Direction::sign);
    let alignment = (reading.trade_response_bps * side / keys.response_scale_bps).clamp(-1.0, 1.0);
    let aligned = alignment.max(0.0);
    let continuation = keys.continuation_persistence * reading.persistence
        + keys.continuation_firmness * (1.0 - reading.fragility)
        + keys.continuation_response * aligned;
    let fading = 1.0 - reading.persistence;
    let exhaustion = keys.exhaustion_fragility * reading.fragility
        + keys.exhaustion_fading * fading
        + keys.exhaustion_no_response * (1.0 - aligned);
    let failed_move = keys.failed_fragility * reading.fragility
        + keys.failed_fading * fading
        + keys.failed_adverse * (-alignment).max(0.0);
    Measured::Ready(TransitionPressure {
        continuation: continuation.clamp(0.0, 1.0),
        exhaustion: exhaustion.clamp(0.0, 1.0),
        failed_move: failed_move.clamp(0.0, 1.0),
    })
}

#[cfg(test)]
mod spec {
    use super::*;

    fn reading(persistence: f64, fragility: f64, response_bps: f64) -> TransitionReading {
        TransitionReading {
            persistence,
            fragility,
            trade_response_bps: response_bps,
            bias: Some(Direction::Up),
        }
    }

    fn scores(reading: TransitionReading) -> TransitionPressure {
        match transition_pressure(reading, &TransitionPressureGaugeSettings::default()) {
            Measured::Ready(scores) => scores,
            other => panic!("{other:?}"),
        }
    }

    fn near(actual: f64, expected: f64) {
        assert!((actual - expected).abs() < 1e-12, "{actual} != {expected}");
    }

    #[test]
    fn continuation_blends_persistence_firmness_and_aligned_response() {
        // 0.50 x 0.8 + 0.25 x (1 - 0.2) + 0.25 x (1 bps / 2 bps)
        near(scores(reading(0.8, 0.2, 1.0)).continuation, 0.725);
        // A response against the move adds nothing.
        near(scores(reading(0.8, 0.2, -1.0)).continuation, 0.6);
    }

    #[test]
    fn exhaustion_blends_fragility_fading_flow_and_missing_response() {
        // 0.45 x 0.6 + 0.35 x (1 - 0.3) + 0.20 x (1 - 0.5)
        near(scores(reading(0.3, 0.6, 1.0)).exhaustion, 0.615);
    }

    #[test]
    fn a_failed_move_needs_a_response_against_the_move() {
        // 0.40 x 0.6 + 0.20 x (1 - 0.3) + 0.40 x (1 bps against / 2 bps)
        near(scores(reading(0.3, 0.6, -1.0)).failed_move, 0.58);
        // A response with the move leaves only fragility and fading flow.
        near(scores(reading(0.3, 0.6, 1.0)).failed_move, 0.38);
    }

    #[test]
    fn the_dominant_target_is_the_largest_score_and_continuation_wins_ties() {
        assert_eq!(
            scores(reading(0.8, 0.2, 1.0)).dominant(),
            Some(TransitionTarget::Continuation)
        );
        assert_eq!(
            scores(reading(0.3, 0.6, 1.0)).dominant(),
            Some(TransitionTarget::Exhaustion)
        );
        let failing = TransitionPressure {
            continuation: 0.1,
            exhaustion: 0.2,
            failed_move: 0.3,
        };
        assert_eq!(failing.dominant(), Some(TransitionTarget::FailedMove));
        let tied = TransitionPressure {
            continuation: 0.4,
            exhaustion: 0.4,
            failed_move: 0.4,
        };
        assert_eq!(tied.dominant(), Some(TransitionTarget::Continuation));
        assert_eq!(TransitionPressure::default().dominant(), None);
    }

    #[test]
    fn no_bias_means_no_response_and_bad_fractions_are_invalid() {
        let neutral = TransitionReading {
            bias: None,
            ..reading(0.8, 0.2, 1.0)
        };
        near(scores(neutral).continuation, 0.6);
        let keys = TransitionPressureGaugeSettings::default();
        for bad in [
            reading(1.2, 0.2, 1.0),
            reading(0.8, -0.1, 1.0),
            reading(0.8, 0.2, f64::NAN),
        ] {
            assert_eq!(transition_pressure(bad, &keys), Measured::Invalid);
        }
    }
}
