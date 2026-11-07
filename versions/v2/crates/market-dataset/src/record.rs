use serde::{Deserialize, Serialize};
use v2_runtime_core::{
    ContextAggregator, ContextSnapshot, EvidenceReplayPolicy, EvidenceSnapshot,
    INTERNAL_MEASUREMENT_SCHEMA_VERSION, MarketEvent, MarketEvidenceStage,
    MarketObservationSnapshot, SharedSettingsSnapshot,
};

use crate::{
    context_payload::context_record_payload,
    record_identity::event_identity,
    record_loss::LossRange,
    record_payload::{evidence_payload, market_payload},
};

pub const DATASET_SCHEMA_VERSION: u32 = 3;
pub const DATASET_PAYLOAD_SCHEMA: &str = "typed-market-payload-v3";

#[derive(Clone, Debug, PartialEq)]
pub struct DatasetRecord {
    pub sequence_first: u64,
    pub sequence: u64,
    pub previous_sequence: Option<u64>,
    pub source_generation: u64,
    pub record_type: String,
    pub event_family: String,
    pub instrument: String,
    pub source: String,
    pub event_time_us: u64,
    pub receive_time_us: u64,
    pub schema_version: u32,
    pub measurement_schema_version: u32,
    pub feature_version: String,
    pub source_revision: u64,
    pub source_fingerprint: u64,
    pub payload_schema: String,
    pub payload_json: String,
    pub loss_stage: Option<String>,
    pub loss_count: u64,
}

impl DatasetRecord {
    #[must_use]
    pub(crate) fn from_market_event(event: &MarketEvent) -> Self {
        let identity = event_identity(event);
        Self {
            sequence_first: identity.sequence_first,
            sequence: identity.sequence,
            previous_sequence: identity.previous_sequence,
            source_generation: identity.source_generation,
            record_type: "normalized_market_event".to_owned(),
            event_family: identity.event_family,
            instrument: identity.instrument,
            source: identity.source,
            event_time_us: identity.event_time_us,
            receive_time_us: identity.receive_time_us,
            schema_version: DATASET_SCHEMA_VERSION,
            measurement_schema_version: INTERNAL_MEASUREMENT_SCHEMA_VERSION,
            feature_version: "source-contract-v2".to_owned(),
            source_revision: identity.revision,
            source_fingerprint: identity.fingerprint,
            payload_schema: DATASET_PAYLOAD_SCHEMA.to_owned(),
            payload_json: market_payload(event).to_string(),
            loss_stage: None,
            loss_count: 0,
        }
    }

    /// Records one normalized event under the exact immutable Settings
    /// authority that admitted it into the runtime.
    #[must_use]
    pub fn from_attributed_market_event(
        event: &MarketEvent,
        settings: &SharedSettingsSnapshot,
    ) -> Self {
        let mut record = Self::from_market_event(event);
        record.source_revision = settings.revision();
        record.source_fingerprint = settings.fingerprint();
        record
    }

    #[must_use]
    pub fn from_evidence(snapshot: &EvidenceSnapshot) -> Self {
        let stage = MarketEvidenceStage::from_settings(None);
        let context = ContextAggregator::from_settings(None).snapshot();
        Self::from_replayable_evidence(snapshot, stage.replay_policy(), &context)
    }

    #[must_use]
    pub fn from_replayable_evidence(
        snapshot: &EvidenceSnapshot,
        policy: &EvidenceReplayPolicy,
        context: &ContextSnapshot,
    ) -> Self {
        Self {
            sequence_first: snapshot.revision,
            sequence: snapshot.revision,
            previous_sequence: None,
            source_generation: 0,
            record_type: "evidence_snapshot".to_owned(),
            event_family: "market_evidence".to_owned(),
            instrument: "MULTI_SOURCE".to_owned(),
            source: "market-evidence".to_owned(),
            event_time_us: snapshot.generated_at_us,
            receive_time_us: snapshot.generated_at_us,
            schema_version: DATASET_SCHEMA_VERSION,
            measurement_schema_version: snapshot.measurement_schema_version,
            feature_version: snapshot.evidence_set_version.clone(),
            source_revision: snapshot.source_revision,
            source_fingerprint: snapshot.source_fingerprint,
            payload_schema: DATASET_PAYLOAD_SCHEMA.to_owned(),
            payload_json: evidence_payload(snapshot, policy, context, "market").to_string(),
            loss_stage: None,
            loss_count: 0,
        }
    }

    /// Persists evidence re-evaluated by a cadence/context tick without
    /// pretending that a new market event caused the revision.
    #[must_use]
    pub fn from_context_evidence(
        snapshot: &EvidenceSnapshot,
        policy: &EvidenceReplayPolicy,
        context: &ContextSnapshot,
    ) -> Self {
        let mut record = Self::from_replayable_evidence(snapshot, policy, context);
        record.payload_json = evidence_payload(snapshot, policy, context, "context").to_string();
        record
    }

    /// Captures the exact cadence and coverage state consumed by downstream
    /// intelligence without granting the dataset any decision authority.
    #[must_use]
    pub fn from_context(observation: &MarketObservationSnapshot) -> Self {
        let snapshot = &observation.context;
        let sequence = snapshot.last_sample_index.unwrap_or(0);
        Self {
            sequence_first: sequence,
            sequence,
            previous_sequence: sequence.checked_sub(1),
            source_generation: 0,
            record_type: "context_snapshot".to_owned(),
            event_family: "time_context".to_owned(),
            instrument: "ACTIVE_MARKET".to_owned(),
            source: "runtime-context".to_owned(),
            event_time_us: observation.observed_at_us,
            receive_time_us: observation.observed_at_us,
            schema_version: DATASET_SCHEMA_VERSION,
            measurement_schema_version: INTERNAL_MEASUREMENT_SCHEMA_VERSION,
            feature_version: "context-cadence-v1".to_owned(),
            source_revision: snapshot.source_revision,
            source_fingerprint: snapshot.source_fingerprint,
            payload_schema: DATASET_PAYLOAD_SCHEMA.to_owned(),
            payload_json: context_record_payload(observation).to_string(),
            loss_stage: None,
            loss_count: 0,
        }
    }

    #[must_use]
    pub fn with_loss(mut self, stage: &str, count: u64) -> Self {
        if count > 0 {
            self.loss_stage = Some(stage.to_owned());
            self.loss_count = count;
        }
        self
    }
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
pub struct SegmentManifest {
    pub capture_run_id: String,
    pub segment_id: u64,
    pub parquet_file: String,
    #[serde(default)]
    pub settings_revision: u64,
    #[serde(default)]
    pub settings_fingerprint: u64,
    pub schema_version: u32,
    #[serde(default)]
    pub measurement_schema_version: u32,
    pub payload_schema: String,
    pub feature_versions: Vec<String>,
    pub sources: Vec<String>,
    pub source_generations: Vec<u64>,
    pub event_time_min_us: u64,
    pub event_time_max_us: u64,
    pub receive_time_min_us: u64,
    pub receive_time_max_us: u64,
    pub row_count: usize,
    pub sequence_gaps: u64,
    pub loss_ranges: Vec<LossRange>,
    pub checksum_sha256: String,
    pub complete: bool,
    pub incomplete_reason: Option<String>,
    pub source_revision: u64,
    pub source_fingerprint: u64,
}
