//! The state of the move: a live label of what the short readings are
//! doing to the move the thesis names. MEASUREMENT of the present instant.
//!
//! Definition: the move is the side of the thesis net `t`, `d = sign(t)`.
//! Each available reading `r` in `[-1, 1]` (trend, shock, withdrawal of
//! liquidity, signed flow, excitation; positive is up) is projected on the
//! move, `a = r x d`. With `n` readings available:
//! `with = sum(max(a, 0)) / n`, `against = sum(max(-a, 0)) / n`.
//! Label: Reverts when `against >= revert_min` and the flow itself has
//! turned (`flow x d < 0`); else Deteriorates when
//! `against >= deteriorate_min`; else Continues when `with >= continue_min`;
//! else Neutral. Without a thesis side or without readings: Neutral.
//! Units: ratios in `[-1, 1]` in, fractions in `[0, 1]` out.
//! Rationale: the question comes from V1 (continuation, deterioration,
//! reversal) without its hand-set weights: every reading counts the same
//! and the rule is symmetric between up and down. The thresholds are
//! settings and hypotheses; nothing here is fitted to history.
//! The label never chooses the side. It may refuse one only when
//! `move_state.veto` is on, which the host applies; it is off by default.
use v2_operation_settings::OperationSnapshot;

use crate::Direction;
use crate::units::{Fraction, Ratio};

/// What the short readings are doing to the move.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum MoveLabel {
    Continues,
    Deteriorates,
    Reverts,
    Neutral,
}

impl MoveLabel {
    /// The label as one fixed word, for a record or a monitor.
    #[must_use]
    pub const fn word(self) -> &'static str {
        match self {
            Self::Continues => "continues",
            Self::Deteriorates => "deteriorates",
            Self::Reverts => "reverts",
            Self::Neutral => "neutral",
        }
    }
}

/// The signed readings of one instant; `None` when a reading is absent.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct MoveReading {
    /// Net of the thesis role: its sign is the move.
    pub thesis: Option<Ratio>,
    pub trend: Option<Ratio>,
    pub shock: Option<Ratio>,
    pub withdrawal: Option<Ratio>,
    pub flow: Option<Ratio>,
    pub excitation: Option<Ratio>,
}

/// The state of the move at one instant. Immutable.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MoveState {
    label: MoveLabel,
    direction: Option<Direction>,
    with: Fraction,
    against: Fraction,
    settings_fingerprint: u64,
}

impl MoveState {
    #[must_use]
    pub const fn label(&self) -> MoveLabel {
        self.label
    }
    /// The side of the move the label speaks about.
    #[must_use]
    pub const fn direction(&self) -> Option<Direction> {
        self.direction
    }
    /// Mean strength of the readings on the side of the move.
    #[must_use]
    pub const fn with(&self) -> Fraction {
        self.with
    }
    /// Mean strength of the readings against the move.
    #[must_use]
    pub const fn against(&self) -> Fraction {
        self.against
    }
    #[must_use]
    pub const fn settings_fingerprint(&self) -> u64 {
        self.settings_fingerprint
    }
}

/// The state of the move of `reading` under `settings`.
#[must_use]
pub fn move_state(reading: MoveReading, settings: &OperationSnapshot) -> MoveState {
    let keys = &settings.direction.move_state;
    let valid = |value: &f64| value.is_finite() && value.abs() <= 1.0;
    let side = reading.thesis.filter(valid).map_or(0.0, |net| {
        if net > 0.0 {
            1.0
        } else if net < 0.0 {
            -1.0
        } else {
            0.0
        }
    });
    let all = [
        reading.trend,
        reading.shock,
        reading.withdrawal,
        reading.flow,
        reading.excitation,
    ];
    let along: Vec<f64> = all
        .iter()
        .flatten()
        .filter(|value| valid(value))
        .map(|value| value * side)
        .collect();
    let mean = |part: fn(f64) -> f64| {
        if along.is_empty() {
            0.0
        } else {
            along.iter().map(|value| part(*value)).sum::<f64>() / along.len() as f64
        }
    };
    let (with, against) = (mean(|a| a.max(0.0)), mean(|a| (-a).max(0.0)));
    let flow_turned = reading
        .flow
        .filter(valid)
        .is_some_and(|flow| flow * side < 0.0);
    let label = if side == 0.0 {
        MoveLabel::Neutral
    } else if against >= keys.revert_min && flow_turned {
        MoveLabel::Reverts
    } else if against >= keys.deteriorate_min && against > 0.0 {
        MoveLabel::Deteriorates
    } else if with >= keys.continue_min && with > 0.0 {
        MoveLabel::Continues
    } else {
        MoveLabel::Neutral
    };
    let direction = match side {
        s if s > 0.0 => Some(Direction::Up),
        s if s < 0.0 => Some(Direction::Down),
        _ => None,
    };
    MoveState {
        label,
        direction,
        with,
        against,
        settings_fingerprint: settings.fingerprint(),
    }
}

#[cfg(test)]
#[path = "move_state_spec.rs"]
mod spec;
