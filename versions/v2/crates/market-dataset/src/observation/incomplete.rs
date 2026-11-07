use std::{fs, path::Path};

use serde::{Deserialize, Serialize};
use v2_market_observation::ObservationFamily;
use v2_runtime_core::SharedSettingsSnapshot;

use super::{
    BaseCaptureRunId, HistoricalOpenInterestDisposition, ObservationLossLineage, RecorderStatus,
    manifest::write_atomic,
};

pub(crate) const INCOMPLETE_MARKER: &str = "INCOMPLETE.json";

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
/// Validated terminal evidence for an exact incomplete observation capture.
pub struct ObservationIncompleteMarker {
    pub schema_version: u32,
    pub observation_schema_version: u32,
    pub settings_revision: u64,
    pub settings_fingerprint: u64,
    pub family_code: u16,
    pub base_capture_run_id: String,
    pub failure_reason_code: u16,
    pub losses: Vec<ObservationLossLineage>,
    pub lineage_overflow: u64,
    pub lost_rows_total: u64,
    pub dispositions: Vec<HistoricalOpenInterestDisposition>,
    pub duplicate_rows: u64,
    pub changed_tuple_rows: u64,
    pub temporal_regression_rows: u64,
    pub settings_mismatch_rows: u64,
    pub duplicate_disposition_overflow: u64,
    pub changed_tuple_disposition_overflow: u64,
    pub temporal_regression_disposition_overflow: u64,
    pub settings_mismatch_disposition_overflow: u64,
    pub complete: bool,
}

pub(crate) fn write_terminal_failed(
    family_root: &Path,
    settings: &SharedSettingsSnapshot,
    base_capture_run_id: &BaseCaptureRunId,
    family: ObservationFamily,
    status: &RecorderStatus,
) -> Result<(), String> {
    write_failed(
        family_root,
        settings,
        base_capture_run_id,
        family,
        status,
        if status.lifecycle() == super::ObservationRecorderLifecycle::NeverStarted {
            1
        } else {
            2
        },
    )
}

fn write_failed(
    family_root: &Path,
    settings: &SharedSettingsSnapshot,
    base_capture_run_id: &BaseCaptureRunId,
    family: ObservationFamily,
    status: &RecorderStatus,
    failure_reason_code: u16,
) -> Result<(), String> {
    let (losses, lineage_overflow) = status.full_capture_lineage()?;
    let (dispositions, overflow) = status.full_capture_dispositions()?;
    let disposition_counts = dispositions
        .iter()
        .try_fold([0_u64; 4], |mut counts, item| {
            let kind = item.validate()?;
            counts[kind.index()] = counts[kind.index()].saturating_add(1);
            Ok::<_, String>(counts)
        })?;
    let marker = ObservationIncompleteMarker {
        schema_version: 1,
        observation_schema_version: v2_market_observation::OBSERVATION_SCHEMA_VERSION,
        settings_revision: settings.revision(),
        settings_fingerprint: settings.fingerprint(),
        family_code: family.code(),
        base_capture_run_id: base_capture_run_id.as_str().to_owned(),
        failure_reason_code,
        lost_rows_total: (losses.len() as u64).saturating_add(lineage_overflow),
        losses,
        lineage_overflow,
        dispositions,
        duplicate_rows: disposition_counts[0].saturating_add(overflow[0]),
        changed_tuple_rows: disposition_counts[1].saturating_add(overflow[1]),
        temporal_regression_rows: disposition_counts[2].saturating_add(overflow[2]),
        settings_mismatch_rows: disposition_counts[3].saturating_add(overflow[3]),
        duplicate_disposition_overflow: overflow[0],
        changed_tuple_disposition_overflow: overflow[1],
        temporal_regression_disposition_overflow: overflow[2],
        settings_mismatch_disposition_overflow: overflow[3],
        complete: false,
    };
    write_marker(family_root, &marker)
}

fn write_marker(family_root: &Path, marker: &ObservationIncompleteMarker) -> Result<(), String> {
    fs::create_dir_all(family_root).map_err(|error| error.to_string())?;
    let _lease = super::acquire_lease(family_root)?;
    for entry in fs::read_dir(family_root).map_err(|error| error.to_string())? {
        let path = entry.map_err(|error| error.to_string())?.path();
        if path.is_dir() && path.join("COMPLETE.json").exists() {
            return Err(
                "cannot publish incomplete marker over a completed observation run".to_owned(),
            );
        }
    }
    let bytes = serde_json::to_vec(marker).map_err(|error| error.to_string())?;
    let path = family_root.join(INCOMPLETE_MARKER);
    if path.exists() {
        return (fs::read(&path).map_err(|error| error.to_string())? == bytes)
            .then_some(())
            .ok_or_else(|| "conflicting observation incomplete marker".to_owned());
    }
    write_atomic(&path, &bytes)
}

pub(crate) fn validate_marker(
    path: &Path,
    expected_base: &BaseCaptureRunId,
    revision: u64,
    fingerprint: u64,
    family: ObservationFamily,
) -> Result<ObservationIncompleteMarker, String> {
    let value: ObservationIncompleteMarker =
        serde_json::from_slice(&fs::read(path).map_err(|error| error.to_string())?)
            .map_err(|error| error.to_string())?;
    let dispositions = value
        .dispositions
        .iter()
        .try_fold([0_u64; 4], |mut counts, item| {
            let kind = item.validate()?;
            counts[kind.index()] = counts[kind.index()].saturating_add(1);
            Ok::<_, String>(counts)
        })?;
    if value.schema_version != 1
        || value.observation_schema_version != v2_market_observation::OBSERVATION_SCHEMA_VERSION
        || value.settings_revision != revision
        || value.settings_fingerprint != fingerprint
        || value.family_code != family.code()
        || value.base_capture_run_id != expected_base.as_str()
        || !matches!(value.failure_reason_code, 1 | 2)
        || value.complete
        || value.lost_rows_total
            != (value.losses.len() as u64).saturating_add(value.lineage_overflow)
        || value.duplicate_rows
            != dispositions[0].saturating_add(value.duplicate_disposition_overflow)
        || value.changed_tuple_rows
            != dispositions[1].saturating_add(value.changed_tuple_disposition_overflow)
        || value.temporal_regression_rows
            != dispositions[2].saturating_add(value.temporal_regression_disposition_overflow)
        || value.settings_mismatch_rows
            != dispositions[3].saturating_add(value.settings_mismatch_disposition_overflow)
        || family != ObservationFamily::HistoricalOpenInterest
            && (!value.dispositions.is_empty()
                || value.duplicate_rows != 0
                || value.changed_tuple_rows != 0
                || value.temporal_regression_rows != 0
                || value.settings_mismatch_rows != 0
                || value.duplicate_disposition_overflow != 0
                || value.changed_tuple_disposition_overflow != 0
                || value.temporal_regression_disposition_overflow != 0
                || value.settings_mismatch_disposition_overflow != 0)
    {
        return Err("invalid observation incomplete marker".to_owned());
    }
    for loss in &value.losses {
        loss.validate_for_family(family)?;
    }
    Ok(value)
}
