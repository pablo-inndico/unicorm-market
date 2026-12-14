use std::{fs, path::Path};

use v2_market_observation::{
    ObservationFamily, OpenInterestObservationSnapshot, ReferenceObservationSnapshot,
};

use crate::{
    DatasetRecord, SegmentManifest, capture_run::verified_completion,
    parquet_read::read_current_rows, verify_capture_run,
};

use super::{
    BaseCaptureRunId, HistoricalReplayAudit, ObservationLossLineage, ObservationRecord,
    read_observation_family, replay_open_interest_records_with_audit,
    replay_open_interest_records_with_audit_at, replay_reference_records,
};

pub(super) mod assessment;

#[derive(Clone, Debug, PartialEq)]
pub enum CausalReplayItem {
    Base(DatasetRecord),
    Observation(ObservationRecord),
    ObservationLoss {
        family: ObservationFamily,
        lineage: ObservationLossLineage,
    },
}

impl CausalReplayItem {
    #[must_use]
    pub fn receive_time_us(&self) -> u64 {
        match self {
            Self::Base(record) => record.receive_time_us,
            Self::Observation(record) => record.observation.header.sample.receive_time_us,
            Self::ObservationLoss { lineage, .. } => lineage.receive_time_us,
        }
    }

    pub(super) fn order(&self) -> (u64, u64, u16, u8, u64, (u8, u64)) {
        match self {
            Self::Base(record) => (
                record.receive_time_us,
                record.event_time_us,
                0,
                0,
                record.source_generation,
                (0, record.sequence),
            ),
            Self::Observation(record) => record.namespaced_causal_order(),
            Self::ObservationLoss { family, lineage } => (
                lineage.receive_time_us,
                lineage.event_time_us,
                family.code(),
                2,
                lineage.source_generation,
                (0, lineage.provider_sequence),
            ),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct CompanionReplay {
    pub items: Vec<CausalReplayItem>,
    pub base_records: usize,
    pub observation_records: usize,
    pub observation_families: usize,
    pub observation_losses: usize,
    pub reference_snapshot: Option<ReferenceObservationSnapshot>,
    pub open_interest_snapshot: Option<OpenInterestObservationSnapshot>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ObservationReplayError {
    pub first_divergent_input: String,
    pub reason: String,
}

pub fn replay_with_observations(
    base_run: &Path,
    observation_root: &Path,
    settings_revision: u64,
    settings_fingerprint: u64,
) -> Result<CompanionReplay, ObservationReplayError> {
    replay_with_observations_internal(
        base_run,
        observation_root,
        settings_revision,
        settings_fingerprint,
        None,
    )
}

/// Replays a linked capture at an explicit deterministic assessment time.
pub fn replay_with_observations_at(
    base_run: &Path,
    observation_root: &Path,
    settings_revision: u64,
    settings_fingerprint: u64,
    assessed_at_us: u64,
) -> Result<CompanionReplay, ObservationReplayError> {
    replay_with_observations_internal(
        base_run,
        observation_root,
        settings_revision,
        settings_fingerprint,
        Some(assessed_at_us),
    )
}

fn replay_with_observations_internal(
    base_run: &Path,
    observation_root: &Path,
    settings_revision: u64,
    settings_fingerprint: u64,
    assessed_at_us: Option<u64>,
) -> Result<CompanionReplay, ObservationReplayError> {
    let (base_capture_run_id, base) = read_verified_base(base_run)?;
    let mut items = base
        .into_iter()
        .map(CausalReplayItem::Base)
        .collect::<Vec<_>>();
    let base_records = items.len();
    let mut observation_records = 0;
    let mut observation_losses = 0;
    let mut observation_families = 0;
    let mut historical_audit = HistoricalReplayAudit::default();
    let mut untimed_losses = Vec::new();
    for family in ObservationFamily::ALL {
        let family_root = super::ObservationRecorderSet::family_root(
            observation_root,
            settings_revision,
            settings_fingerprint,
            &base_capture_run_id,
            family,
        );
        let capture = read_observation_family(
            observation_root,
            &base_capture_run_id,
            settings_revision,
            settings_fingerprint,
            family,
        )
        .map_err(|reason| ObservationReplayError {
            first_divergent_input: format!("observation/family-{:02}", family.code()),
            reason,
        })?;
        if capture.incomplete.is_some() {
            return Err(ObservationReplayError {
                first_divergent_input: family_root
                    .join(super::INCOMPLETE_MARKER)
                    .display()
                    .to_string(),
                reason: "incomplete observation family capture".to_owned(),
            });
        }
        super::liquidation::without_settings(&capture.records).map_err(|reason| {
            ObservationReplayError {
                first_divergent_input: family_root.display().to_string(),
                reason,
            }
        })?;
        if !capture.records.is_empty() || !capture.losses.is_empty() || capture.lineage_overflow > 0
        {
            observation_families += 1;
        }
        observation_records += capture.records.len();
        observation_losses += capture.losses.len() + capture.lineage_overflow as usize;
        if family == ObservationFamily::HistoricalOpenInterest {
            historical_audit.dispositions = capture.historical_dispositions;
            historical_audit.duplicate_overflow = capture.duplicate_disposition_overflow;
            historical_audit.changed_tuple_overflow = capture.changed_tuple_disposition_overflow;
            historical_audit.temporal_regression_overflow =
                capture.temporal_regression_disposition_overflow;
            historical_audit.settings_mismatch_overflow =
                capture.settings_mismatch_disposition_overflow;
            historical_audit.losses = capture.losses.clone();
            historical_audit.lineage_overflow = capture.lineage_overflow;
        } else if capture.lineage_overflow != 0 {
            untimed_losses.push((family, capture.lineage_overflow));
        }
        items.extend(
            capture
                .records
                .into_iter()
                .map(CausalReplayItem::Observation),
        );
        items.extend(
            capture
                .losses
                .into_iter()
                .map(|lineage| CausalReplayItem::ObservationLoss { family, lineage }),
        );
    }
    items.sort_by_key(CausalReplayItem::order);
    let full_capture = assessed_at_us.is_none();
    let assessed_at_us =
        assessment::resolve(&items, &historical_audit, &untimed_losses, assessed_at_us)?;
    let observation_inputs = items
        .iter()
        .filter_map(|item| match item {
            CausalReplayItem::Observation(record) => Some(record.clone()),
            _ => None,
        })
        .collect::<Vec<_>>();
    let reference_records = observation_inputs
        .iter()
        .filter(|record| record.reference.is_some())
        .cloned()
        .collect::<Vec<_>>();
    let reference_snapshot =
        replay_reference_records(&reference_records).map_err(|error| ObservationReplayError {
            first_divergent_input: error.first_divergent_input,
            reason: error.reason,
        })?;
    let replay_open_interest = if full_capture {
        replay_open_interest_records_with_audit
    } else {
        replay_open_interest_records_with_audit_at
    };
    let open_interest_snapshot =
        replay_open_interest(&observation_inputs, historical_audit, assessed_at_us).map_err(
            |error| ObservationReplayError {
                first_divergent_input: error.first_divergent_input,
                reason: error.reason,
            },
        )?;
    Ok(CompanionReplay {
        items,
        base_records,
        observation_records,
        observation_families,
        observation_losses,
        reference_snapshot,
        open_interest_snapshot,
    })
}

pub(super) fn read_verified_base(
    run: &Path,
) -> Result<(BaseCaptureRunId, Vec<DatasetRecord>), ObservationReplayError> {
    let integrity = verify_capture_run(run);
    if !integrity.complete {
        return Err(ObservationReplayError {
            first_divergent_input: integrity
                .first_divergent_input
                .unwrap_or_else(|| run.display().to_string()),
            reason: integrity
                .reason
                .unwrap_or_else(|| "base replay failed".to_owned()),
        });
    }
    let completion = verified_completion(run).map_err(|reason| replay_error(run, reason))?;
    let base_capture_run_id = BaseCaptureRunId::new(completion.capture_run_id)
        .map_err(|reason| replay_error(run, reason))?;
    let mut manifests = fs::read_dir(run)
        .map_err(|error| replay_error(run, error.to_string()))?
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| {
            path.file_name()
                .is_some_and(|name| name.to_string_lossy().ends_with(".manifest.json"))
        })
        .collect::<Vec<_>>();
    manifests.sort();
    let mut records = Vec::new();
    for path in manifests {
        let manifest: SegmentManifest = serde_json::from_slice(
            &fs::read(&path).map_err(|error| replay_error(&path, error.to_string()))?,
        )
        .map_err(|error| replay_error(&path, error.to_string()))?;
        let parquet = run.join(manifest.parquet_file);
        records
            .extend(read_current_rows(&parquet).map_err(|reason| replay_error(&parquet, reason))?);
    }
    Ok((base_capture_run_id, records))
}

fn replay_error(path: &Path, reason: String) -> ObservationReplayError {
    ObservationReplayError {
        first_divergent_input: path.display().to_string(),
        reason,
    }
}

#[cfg(test)]
pub(super) fn order_for_test(value: &CausalReplayItem) -> (u64, u64, u16, u8, u64, (u8, u64)) {
    value.order()
}
