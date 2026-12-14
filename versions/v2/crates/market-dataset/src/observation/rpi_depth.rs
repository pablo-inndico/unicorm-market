//! Dedicated byte-bounded persistence and replay for RPI-inclusive depth.

mod cursor;
mod cursor_provenance;
mod generation_codec;
mod manifest;
mod reader;
mod record;
mod replay;
pub(super) use replay::replay_rpi_depth_records_located;
mod validation;
mod validation_provenance;
mod writer;
mod writer_state;
mod writer_worker;

#[cfg(test)]
mod spec;

use v2_market_observation::{
    RpiDepthGridProvenance, RpiDepthLossLineage, RpiDepthObservation, RpiDepthQualitySnapshot,
    SourceIdentity,
};
use v2_runtime_core::InstrumentGrid;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RpiDepthGenerationReason {
    Started,
    Recovery,
}

/// Exact generation grid metadata, with a decode-only legacy state for existing rows.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RpiDepthGenerationMetadata {
    /// A generation decoded from the original row code, before provenance was persisted.
    LegacyUnavailable,
    /// Exact grid plus the provider metadata that established it.
    Exact {
        grid: InstrumentGrid,
        provenance: RpiDepthGridProvenance,
    },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct RpiDepthGenerationRecord {
    pub identity: SourceIdentity,
    pub previous_generation: Option<u64>,
    pub transition_time_us: u64,
    pub reason: RpiDepthGenerationReason,
    pub metadata: RpiDepthGenerationMetadata,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct RpiDepthQualityRecord {
    pub identity: SourceIdentity,
    pub measured_at_us: u64,
    pub apply_ordinal: u64,
    pub quality: RpiDepthQualitySnapshot,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum RpiDepthRecord {
    Observation(RpiDepthObservation),
    Loss(RpiDepthLossLineage),
    Generation(RpiDepthGenerationRecord),
    Quality(RpiDepthQualityRecord),
}

pub use manifest::{RpiDepthCapture, RpiDepthRecorderLossCause, RpiDepthRecorderLossLineage};
pub use reader::read_rpi_depth_capture;
pub use record::{
    RPI_DEPTH_SEGMENT_SCHEMA_VERSION, decode_rpi_depth_segment, encode_rpi_depth_segment,
};
pub use replay::{RpiDepthReplay, replay_rpi_depth_records};
pub use writer::{
    RpiDepthRecorder, RpiDepthRecorderAdmission, RpiDepthRecorderConfig, RpiDepthRecorderPressure,
    RpiDepthRecorderStatus,
};

pub(crate) use manifest::{
    RpiDepthCompletion, RpiDepthSegmentManifest, write_completion, write_segment_manifest,
};
#[cfg(test)]
pub(crate) use record::encode_rpi_depth_row;
pub(crate) use record::{append_rpi_depth_row, new_rpi_depth_segment};
pub(crate) use validation::{record_identity, record_lineage};

// WRITER_PROBE_TEST_BEGIN
#[cfg(all(
    feature = "roadmap-5e",
    any(test, feature = "continuation-file-test-support")
))]
mod writer_probe;
#[cfg(all(
    feature = "roadmap-5e",
    any(test, feature = "continuation-file-test-support")
))]
pub use writer_probe::{
    RpiDepthWriterProbe, RpiDepthWriterSnapshot, RpiDepthWriterStage, RpiDepthWriterStageSnapshot,
};
// WRITER_PROBE_TEST_END
