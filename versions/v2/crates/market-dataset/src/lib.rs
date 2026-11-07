//! Asynchronous segmented Parquet recording for reproducible market research.

mod base_writer_lease;
#[cfg(test)]
mod base_writer_lease_spec;
mod capture_run;
mod compatibility;
mod context_payload;
mod continuity;
#[cfg(feature = "roadmap-5e")]
mod observation;
/// Actor-side immutable omission archive storage; never a hot-admission API.
#[cfg(feature = "roadmap-5e")]
pub use observation::archive;
/// Bounded actor-side candidate framing; never a replay or durability certificate.
#[cfg(feature = "roadmap-5e")]
pub use observation::continuation;
mod parquet_read;
mod parquet_segment;
mod parquet_write;
mod record;
mod record_identity;
mod record_loss;
mod record_payload;
mod recorder;
mod recorder_admission;
mod recorder_completion;
mod recorder_control;
mod recorder_drop;
mod recorder_status;
mod recorder_storage;
mod recorder_worker;
mod recorder_worker_support;
mod segment_manifest;
mod semantic_compare;
mod semantic_context;
mod semantic_context_market;
mod semantic_decode;
mod semantic_evidence;
mod semantic_evidence_replay;
mod semantic_market;
mod semantic_replay;
mod verification;

pub use compatibility::{
    CompatibleDatasetSegment, LegacyDiagnosticRecord, read_compatible_segment,
};
#[cfg(feature = "roadmap-5e")]
pub use observation::rpi_depth::{
    RPI_DEPTH_SEGMENT_SCHEMA_VERSION, RpiDepthCapture, RpiDepthGenerationMetadata,
    RpiDepthGenerationReason, RpiDepthGenerationRecord, RpiDepthQualityRecord, RpiDepthRecord,
    RpiDepthRecorder, RpiDepthRecorderAdmission, RpiDepthRecorderConfig, RpiDepthRecorderLossCause,
    RpiDepthRecorderLossLineage, RpiDepthRecorderPressure, RpiDepthRecorderStatus, RpiDepthReplay,
    decode_rpi_depth_segment, encode_rpi_depth_segment, read_rpi_depth_capture,
    replay_rpi_depth_records,
};
#[cfg(feature = "roadmap-5e")]
pub use observation::{
    BaseCaptureRunId, CausalReplayItem, CompanionReplay, HistoricalDispositionAccounting,
    HistoricalDispositionAdmission, HistoricalOpenInterestDisposition,
    HistoricalOpenInterestDispositionKind, HistoricalOpenInterestLossTuple,
    LiquidationQualityInputs, LiquidationQualityRead, LiquidationRecordContext, LiquidationReplay,
    LiquidationReplayError, ObservationAdmission, ObservationFamilyCapture,
    ObservationIncompleteMarker, ObservationLossAccounting, ObservationLossCause,
    ObservationLossLineage, ObservationLossRetention, ObservationRecord,
    ObservationRecorderLifecycle, ObservationRecorderSet, ObservationRecorderStatus,
    ObservationReplayError, OpenInterestRecordContext, OpenInterestReplayError,
    ReferenceBoundaryRecord, ReferenceInputRecord, ReferenceRecordContext, ReferenceReplayError,
    read_legacy_observation_family, read_observation_family, replay_liquidation_family,
    replay_liquidation_records, replay_open_interest_records, replay_open_interest_records_at,
    replay_reference_records, replay_with_observations, replay_with_observations_at,
};
#[cfg(feature = "roadmap-5e")]
pub use observation::{
    GlobalAccountPublicationContext, GlobalAccountRecordContext, GlobalAccountReplayError,
    GlobalAccountReplayTarget, replay_global_account_family_at,
    replay_global_account_publication_at,
};
pub use record::{DATASET_PAYLOAD_SCHEMA, DATASET_SCHEMA_VERSION, DatasetRecord, SegmentManifest};
pub use record_loss::{DatasetLossAttribution, LossRange};
pub use recorder::AsyncDatasetRecorder;
pub use recorder_status::DatasetRecorderStatus;
pub use verification::{ReplayIntegrity, verify_capture_run};

#[cfg(test)]
mod compatibility_spec;
#[cfg(all(test, feature = "roadmap-5e"))]
mod observation_spec;
#[cfg(all(test, feature = "roadmap-5e"))]
mod open_interest_persistence_spec;
#[cfg(all(test, feature = "roadmap-5e"))]
mod reference_persistence_spec;
#[cfg(test)]
#[path = "lib_spec.rs"]
mod spec;

#[cfg(all(feature = "roadmap-5e", feature = "continuation-file-test-support"))]
pub use observation::RecorderTestGate;
