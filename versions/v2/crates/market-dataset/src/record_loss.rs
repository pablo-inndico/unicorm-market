use serde::{Deserialize, Serialize};
use v2_runtime_core::INTERNAL_MEASUREMENT_SCHEMA_VERSION;

use crate::{DATASET_PAYLOAD_SCHEMA, DATASET_SCHEMA_VERSION, DatasetRecord};

/// One bounded loss fact, attributed to the owner and source boundary where it
/// occurred. Zero sequence fields mean that the source is not sequence based.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DatasetLossAttribution {
    pub stage: String,
    pub source: String,
    pub instrument: String,
    pub event_family: String,
    pub source_generation: u64,
    pub first_sequence: u64,
    pub final_sequence: u64,
    pub previous_sequence: Option<u64>,
    pub count: u64,
    pub observed_at_us: u64,
    pub source_revision: u64,
    pub source_fingerprint: u64,
}

impl DatasetRecord {
    #[must_use]
    pub fn loss_marker(
        stage: &str,
        count: u64,
        instrument: &str,
        observed_at_us: u64,
        source_revision: u64,
        source_fingerprint: u64,
    ) -> Self {
        Self::loss_marker_attributed(&DatasetLossAttribution {
            stage: stage.to_owned(),
            source: "runtime-loss-lineage".to_owned(),
            instrument: instrument.to_owned(),
            event_family: "loss_lineage".to_owned(),
            source_generation: 0,
            first_sequence: 0,
            final_sequence: 0,
            previous_sequence: None,
            count,
            observed_at_us,
            source_revision,
            source_fingerprint,
        })
    }

    #[must_use]
    pub fn loss_marker_attributed(loss: &DatasetLossAttribution) -> Self {
        Self {
            sequence_first: loss.first_sequence,
            sequence: loss.final_sequence,
            previous_sequence: loss.previous_sequence,
            source_generation: loss.source_generation,
            record_type: "loss_lineage".to_owned(),
            event_family: loss.event_family.clone(),
            instrument: loss.instrument.clone(),
            source: loss.source.clone(),
            event_time_us: loss.observed_at_us,
            receive_time_us: loss.observed_at_us,
            schema_version: DATASET_SCHEMA_VERSION,
            measurement_schema_version: INTERNAL_MEASUREMENT_SCHEMA_VERSION,
            feature_version: "loss-lineage-v1".to_owned(),
            source_revision: loss.source_revision,
            source_fingerprint: loss.source_fingerprint,
            payload_schema: DATASET_PAYLOAD_SCHEMA.to_owned(),
            payload_json: serde_json::json!({
                "kind":"loss_lineage","stage":loss.stage,"count":loss.count,
                "source":loss.source,"family":loss.event_family,
                "generation":loss.source_generation,"first":loss.first_sequence,
                "last":loss.final_sequence,"previous":loss.previous_sequence
            })
            .to_string(),
            loss_stage: Some(loss.stage.clone()),
            loss_count: loss.count,
        }
    }

    #[must_use]
    pub(crate) fn loss_marker_from_record(record: &Self, stage: &str, count: u64) -> Self {
        Self {
            sequence_first: record.sequence_first,
            sequence: record.sequence,
            previous_sequence: record.previous_sequence,
            source_generation: record.source_generation,
            record_type: "loss_lineage".to_owned(),
            event_family: record.event_family.clone(),
            instrument: record.instrument.clone(),
            source: record.source.clone(),
            event_time_us: record.event_time_us,
            receive_time_us: record.receive_time_us,
            schema_version: DATASET_SCHEMA_VERSION,
            measurement_schema_version: record.measurement_schema_version,
            feature_version: "loss-lineage-v1".to_owned(),
            source_revision: record.source_revision,
            source_fingerprint: record.source_fingerprint,
            payload_schema: DATASET_PAYLOAD_SCHEMA.to_owned(),
            payload_json: serde_json::json!({
                "kind":"loss_lineage","stage":stage,"count":count,
                "source":record.source,"family":record.event_family,
                "generation":record.source_generation,"first":record.sequence_first,
                "last":record.sequence
            })
            .to_string(),
            loss_stage: Some(stage.to_owned()),
            loss_count: count,
        }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
pub struct LossRange {
    pub source: String,
    pub instrument: String,
    pub event_family: String,
    pub source_generation: u64,
    pub after_sequence: u64,
    pub before_sequence: u64,
    pub stage: String,
    pub count: u64,
}
