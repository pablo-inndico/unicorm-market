//! The direction host: where the accepted, immutable snapshots of the main
//! flow become the inputs of the direction pieces, and where pieces, zone
//! map and fusion run once per decision instant.
//!
//! MEASUREMENT ONLY. Nothing here decides, sizes, opens or closes anything:
//! the output is a record for the direction scoreboard. `direction.mode`
//! has two values, `off` (default) and `measure`; there is no acting mode.
//! The crate is pure: no clock, no I/O, no shared state.

mod context_scale;
pub mod edge;
#[cfg(test)]
mod edge_spec;
pub mod edge_units;
pub use context_scale::context_scale;
mod input;
#[cfg(test)]
mod input_spec;

pub use input::DecisionInput;
mod measure;
#[cfg(test)]
mod measure_spec;

pub use measure::{Call, Measurement, NoCall, measure};
mod live;
#[cfg(test)]
mod live_spec;

pub use live::Picture;
mod live_row;
pub use live_row::LiveRow;
mod log;
#[cfg(test)]
mod log_spec;

pub use log::DecisionLog;
mod barrier;
#[cfg(test)]
mod barrier_spec;

pub use barrier::{MeasurementBarrier, measurement_barrier};
#[cfg(test)]
mod fixtures;
pub mod grid;
#[cfg(test)]
mod grid_spec;
mod held;
#[cfg(test)]
mod held_spec;
pub use held::HeldVotes;
mod interest;
#[cfg(test)]
mod interest_spec;
mod state;
#[cfg(test)]
mod state_spec;

pub use state::{Applied, Refused, RollingState};
mod readings;
#[cfg(test)]
mod readings_cross_spec;
#[cfg(test)]
mod readings_rung_spec;
#[cfg(test)]
mod readings_spec;

pub use readings::{Readings, RungReadings};
mod band_tally;
mod bands;
#[cfg(test)]
mod bands_spec;
mod events;
mod pieces;
mod plain;
#[cfg(test)]
mod plain_spec;
#[cfg(test)]
mod rolling_spec;
pub mod rungs;
mod tables;
pub use tables::{SHARE_BANDS, ScoreTables, score_tables};
mod basis;
pub use basis::BasisLevel;
mod brake;
mod exhaustion;
mod location;
mod rejection;
pub use exhaustion::Spent;
pub use rejection::RejectionMemory;
mod evidence_vector;
mod level_map;
mod pressure;
mod pulled;
pub use evidence_vector::{Reading, evidence_vector};
pub use level_map::{Level, LevelMap};
mod forced_closes;
pub use forced_closes::ForcedCloses;
mod resting_depth;
pub use resting_depth::{REACH_BPS, RestingDepth};
mod visits;
pub use pressure::Pressure;
mod volume;
mod warm;
#[cfg(test)]
mod warm_spec;
pub use warm::{Cold, Warmth};
mod windows;
pub use plain::{LogRecord, PieceRow, PressureRow, ZoneRow};
#[cfg(test)]
mod channel_spec;
mod persistence;
#[cfg(test)]
mod persistence_spec;
#[cfg(test)]
mod roles_spec;
#[cfg(test)]
mod scenario_spec;

/// Stable identity of a measurement segment including both immutable Settings revisions.
pub fn measurement_scope(
    applied: &v2_runtime_core::SettingsSnapshot,
    operation: &v2_operation_settings::OperationSnapshot,
) -> String {
    format!(
        "v1/{:?}/{:?}/{}/{}/{}/{}/{}",
        applied.candidate().venue,
        applied.candidate().market_type,
        applied.pair().as_str(),
        applied.revision(),
        applied.fingerprint(),
        operation.revision(),
        operation.fingerprint()
    )
}
