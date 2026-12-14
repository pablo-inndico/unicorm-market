//! Operation settings: the parameters the entry signals, their market
//! context, the volatility barriers, the probability samples, the warm-up,
//! the control-advantage rule and the in-trade supervision operate with.
//!
//! Same contract as the general Settings of `runtime-core`: the operator
//! edits an `OperationCandidate`, validation accepts or rejects it whole,
//! and an accepted candidate becomes an immutable `OperationSnapshot` with a
//! revision and a fingerprint, shared by reference (`Arc`). No component
//! holds its own copy of a parameter and none can change one while a
//! process runs: new values need a new snapshot, so every decision can name
//! the exact parameters it was taken with.
//!
//! Pure contract crate: no I/O, no clock, no dependency. It is separate
//! from the general Settings schema because that schema is frozen while
//! the evidence capture runs; it is meant to become a section of it.
#[macro_use]
mod sections;
mod sections_execution;
mod sections_exit;
mod sections_intake;
#[macro_use]
mod vote_scale;
mod sections_channel;
mod sections_context_scale;
mod sections_conviction;
mod sections_direction;
mod sections_gauges;
mod sections_host;
mod sections_level_map;
mod sections_pieces;
mod sections_ported;
mod sections_pullback;
mod sections_states;
mod sections_supervisor;
mod sections_wall;
mod text;
mod validate;
mod validate_direction;
mod validate_exit;

pub use sections::{
    BarrierSettings, CadenceSettings, CalibrationSettings, ContextSettings, ControlSettings,
    DepletionSettings, OfiSettings, SweepSettings, WarmupSettings,
};
pub use sections_channel::ChannelSettings;
pub use sections_context_scale::ContextScaleSettings;
pub use sections_conviction::{ConvictionSettings, ExposureSettings};
pub use sections_direction::*;
pub use sections_execution::{ExecutionChoice, ExecutionSettings};
pub use sections_exit::{
    ExtensionSettings, Horizons, PassageSettings, RatchetSettings, ResponseSettings,
    SupervisionSettings, VolatilitySettings,
};
pub use sections_gauges::*;
pub use sections_host::*;
pub use sections_intake::IntakeSettings;
pub use sections_level_map::LevelMapSettings;
pub use sections_pieces::*;
pub use sections_ported::*;
pub use sections_pullback::PullbackSettings;
pub use sections_states::*;
pub use sections_supervisor::SupervisorSettings;
pub use sections_wall::WallSettings;
pub use validate::SAMPLE_FLOOR;
pub use validate_exit::CELL_SAMPLE_FLOOR;
pub use vote_scale::VoteScale;

use std::ops::Deref;
use std::sync::Arc;

/// Why a text or a candidate was not accepted.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum OperationSettingsError {
    /// Line number without a `key = value` shape.
    Malformed(usize),
    UnknownKey(String),
    DuplicateKey(String),
    /// The value is not of the key's type.
    InvalidValue(String),
    /// The value is outside the key's admissible range.
    OutOfRange(String),
}

/// Editable operation settings: not usable until accepted.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct OperationCandidate {
    pub ofi: OfiSettings,
    pub sweep: SweepSettings,
    pub depletion: DepletionSettings,
    pub context: ContextSettings,
    pub barriers: BarrierSettings,
    pub cadence: CadenceSettings,
    pub calibration: CalibrationSettings,
    pub warmup: WarmupSettings,
    pub control: ControlSettings,
    pub supervision: SupervisionSettings,
    pub passage: PassageSettings,
    pub ratchet: RatchetSettings,
    pub extension: ExtensionSettings,
    pub response: ResponseSettings,
    pub volatility: VolatilitySettings,
    pub intake: IntakeSettings,
    pub execution: ExecutionSettings,
    pub pieces: PieceSettings,
    pub direction: DirectionSettings,
    pub retention: RetentionSettings,
}

impl OperationCandidate {
    /// Validates and seals the candidate as revision `revision`.
    pub fn accept(&self, revision: u64) -> Result<SharedOperationSnapshot, OperationSettingsError> {
        self.validate()?;
        Ok(Arc::new(OperationSnapshot {
            revision,
            fingerprint: self.fingerprint(),
            candidate: *self,
        }))
    }
}

/// Accepted operation settings: immutable, identified and shared.
#[derive(Debug, PartialEq)]
pub struct OperationSnapshot {
    revision: u64,
    fingerprint: u64,
    candidate: OperationCandidate,
}

/// The one way a snapshot travels between components.
pub type SharedOperationSnapshot = Arc<OperationSnapshot>;

impl OperationSnapshot {
    pub fn revision(&self) -> u64 {
        self.revision
    }
    /// Hash of the accepted values; equal values have equal fingerprints.
    pub fn fingerprint(&self) -> u64 {
        self.fingerprint
    }
    pub fn candidate(&self) -> &OperationCandidate {
        &self.candidate
    }
    /// The same snapshot, same revision and fingerprint, with the three
    /// context windows of the ladder, and the thesis window when
    /// `context_scale.thesis` is on, multiplied by `scale`
    /// (`direction-host::context_scale`). The scale is derived from the
    /// recorded market at each instant, so a decision stays reproducible
    /// from the accepted settings and its inputs. Windows are rounded
    /// down to whole seconds and kept in their order.
    #[must_use]
    pub fn with_context_scale(&self, scale: f64) -> Self {
        let mut candidate = self.candidate;
        if scale.is_finite() && scale > 0.0 && scale != 1.0 {
            let ladder = &mut candidate.direction.ladder;
            let scaled = |us: u64| ((us as f64 * scale) as u64 / 1_000_000).max(1) * 1_000_000;
            if candidate.direction.context_scale.thesis {
                ladder.thesis_us = scaled(ladder.thesis_us);
            }
            ladder.context_short_us = scaled(ladder.context_short_us);
            ladder.context_mid_us = scaled(ladder.context_mid_us).max(ladder.context_short_us);
            ladder.context_long_us = scaled(ladder.context_long_us).max(ladder.context_mid_us);
        }
        Self {
            revision: self.revision,
            fingerprint: self.fingerprint,
            candidate,
        }
    }
}

impl Deref for OperationSnapshot {
    type Target = OperationCandidate;
    fn deref(&self) -> &OperationCandidate {
        &self.candidate
    }
}

#[path = "channel_settings_spec.rs"]
mod channel_settings_spec;
#[path = "direction_settings_spec.rs"]
mod direction_settings_spec;
#[cfg(test)]
#[path = "execution_settings_spec.rs"]
mod execution_settings_spec;
#[path = "exit_settings_spec.rs"]
mod exit_settings_spec;
#[path = "intake_settings_spec.rs"]
mod intake_settings_spec;
#[path = "piece_settings_spec.rs"]
mod piece_settings_spec;
#[cfg(test)]
mod reading_settings_spec;
#[path = "settings_spec.rs"]
mod settings_spec;
#[path = "state_settings_spec.rs"]
mod state_settings_spec;
