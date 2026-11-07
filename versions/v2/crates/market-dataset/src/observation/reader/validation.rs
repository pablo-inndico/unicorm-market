use std::path::Path;

use v2_market_observation::ObservationFamily;

use crate::observation::{
    BaseCaptureRunId, LEGACY_OBSERVATION_SEGMENT_SCHEMA_VERSION,
    OBSERVATION_SEGMENT_SCHEMA_VERSION, ObservationCompletion, ObservationSegmentManifest,
};

pub(super) fn validate_completion(
    value: &ObservationCompletion,
    run: &Path,
    base_capture_run_id: Option<&BaseCaptureRunId>,
    revision: u64,
    fingerprint: u64,
    family: ObservationFamily,
) -> Result<(), String> {
    let schema_matches = match base_capture_run_id {
        Some(expected) => {
            value.schema_version == OBSERVATION_SEGMENT_SCHEMA_VERSION
                && value.base_capture_run_id == expected.as_str()
        }
        None => {
            value.schema_version == LEGACY_OBSERVATION_SEGMENT_SCHEMA_VERSION
                && value.base_capture_run_id.is_empty()
        }
    };
    let run_id = run.file_name().unwrap_or_default().to_string_lossy();
    if !schema_matches
        || value.observation_schema_version != v2_market_observation::OBSERVATION_SCHEMA_VERSION
        || value.capture_run_id != run_id
        || value.family_code != family.code()
        || value.settings_revision != revision
        || value.settings_fingerprint != fingerprint
        || !value.complete
    {
        return Err(
            if base_capture_run_id
                .is_some_and(|expected| value.base_capture_run_id != expected.as_str())
            {
                "observation base capture identity mismatch".to_owned()
            } else {
                "unsupported observation completion".to_owned()
            },
        );
    }
    Ok(())
}

pub(super) fn validate_manifest(
    value: &ObservationSegmentManifest,
    completion: &ObservationCompletion,
) -> Result<(), String> {
    if value.schema_version != completion.schema_version
        || value.observation_schema_version != v2_market_observation::OBSERVATION_SCHEMA_VERSION
        || value.capture_run_id != completion.capture_run_id
        || value.base_capture_run_id != completion.base_capture_run_id
        || value.family_code != completion.family_code
        || value.settings_revision != completion.settings_revision
        || value.settings_fingerprint != completion.settings_fingerprint
        || !value.complete
    {
        return Err(
            if value.base_capture_run_id != completion.base_capture_run_id {
                "observation base capture identity mismatch".to_owned()
            } else {
                "unsupported observation segment manifest".to_owned()
            },
        );
    }
    let family = ObservationFamily::from_code(value.family_code)
        .map_err(|_| "invalid observation manifest family".to_owned())?;
    for lineage in &value.losses {
        lineage.validate_for_family(family)?;
    }
    if family != ObservationFamily::HistoricalOpenInterest
        && (!value.historical_dispositions.is_empty()
            || value.duplicate_disposition_overflow > 0
            || value.changed_tuple_disposition_overflow > 0
            || value.temporal_regression_disposition_overflow > 0
            || value.settings_mismatch_disposition_overflow > 0)
    {
        return Err("historical disposition family mismatch".to_owned());
    }
    for disposition in &value.historical_dispositions {
        disposition.validate()?;
    }
    Ok(())
}
