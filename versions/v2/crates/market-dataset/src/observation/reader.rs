use std::{fs, path::Path};

use sha2::{Digest, Sha256};
use v2_market_observation::ObservationFamily;

use super::incomplete::{INCOMPLETE_MARKER, ObservationIncompleteMarker, validate_marker};
use super::{
    BaseCaptureRunId, HistoricalOpenInterestDisposition, ObservationCompletion,
    ObservationLossLineage, ObservationRecord, ObservationRecorderSet, ObservationSegmentManifest,
    decode_segment,
};

mod validation;
use validation::{validate_completion, validate_manifest};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ObservationFamilyCapture {
    pub base_capture_run_id: Option<BaseCaptureRunId>,
    pub incomplete: Option<ObservationIncompleteMarker>,
    pub records: Vec<ObservationRecord>,
    pub losses: Vec<ObservationLossLineage>,
    pub lineage_overflow: u64,
    pub historical_dispositions: Vec<HistoricalOpenInterestDisposition>,
    pub duplicate_disposition_overflow: u64,
    pub changed_tuple_disposition_overflow: u64,
    pub temporal_regression_disposition_overflow: u64,
    pub settings_mismatch_disposition_overflow: u64,
}

pub fn read_observation_family(
    root: &Path,
    base_capture_run_id: &BaseCaptureRunId,
    settings_revision: u64,
    settings_fingerprint: u64,
    family: ObservationFamily,
) -> Result<ObservationFamilyCapture, String> {
    let family_root = ObservationRecorderSet::family_root(
        root,
        settings_revision,
        settings_fingerprint,
        base_capture_run_id,
        family,
    );
    read_family_root(
        &family_root,
        Some(base_capture_run_id),
        settings_revision,
        settings_fingerprint,
        family,
        false,
    )
}

pub fn read_legacy_observation_family(
    root: &Path,
    settings_revision: u64,
    settings_fingerprint: u64,
    family: ObservationFamily,
) -> Result<ObservationFamilyCapture, String> {
    let family_root = root
        .join(format!(
            "settings-{settings_revision}-{settings_fingerprint:016x}"
        ))
        .join(format!("family-{:02}", family.code()));
    read_family_root(
        &family_root,
        None,
        settings_revision,
        settings_fingerprint,
        family,
        false,
    )
}

fn read_family_root(
    family_root: &Path,
    base_capture_run_id: Option<&BaseCaptureRunId>,
    settings_revision: u64,
    settings_fingerprint: u64,
    family: ObservationFamily,
    recorded_order: bool,
) -> Result<ObservationFamilyCapture, String> {
    if !family_root.exists() {
        return Ok(ObservationFamilyCapture {
            base_capture_run_id: base_capture_run_id.cloned(),
            ..ObservationFamilyCapture::default()
        });
    }
    let incomplete = family_root.join(INCOMPLETE_MARKER);
    let marker_candidates = fs::read_dir(family_root)
        .map_err(|error| error.to_string())?
        .flatten()
        .filter(|entry| {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            name.starts_with("INCOMPLETE") && name.ends_with(".json")
        })
        .count();
    if marker_candidates > 1 {
        return Err("ambiguous observation incomplete markers".to_owned());
    }
    if incomplete.exists() {
        let expected = base_capture_run_id
            .ok_or_else(|| "legacy observation cannot contain incomplete marker".to_owned())?;
        let marker = validate_marker(
            &incomplete,
            expected,
            settings_revision,
            settings_fingerprint,
            family,
        )?;
        let complete_run_exists = fs::read_dir(family_root)
            .map_err(|error| error.to_string())?
            .flatten()
            .map(|entry| entry.path())
            .filter(|path| path.is_dir())
            .any(|path| path.join("COMPLETE.json").exists());
        if complete_run_exists {
            return Err("ambiguous complete and incomplete observation family".to_owned());
        }
        return Ok(ObservationFamilyCapture {
            base_capture_run_id: Some(expected.clone()),
            incomplete: Some(marker),
            ..ObservationFamilyCapture::default()
        });
    }
    let mut runs = fs::read_dir(family_root)
        .map_err(|error| error.to_string())?
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.is_dir())
        .collect::<Vec<_>>();
    runs.sort();
    if base_capture_run_id.is_some() && runs.len() > 1 {
        return Err(format!(
            "ambiguous observation runs: {}",
            family_root.display()
        ));
    }
    let mut capture = ObservationFamilyCapture {
        base_capture_run_id: base_capture_run_id.cloned(),
        ..ObservationFamilyCapture::default()
    };
    for run in runs {
        read_run(
            &run,
            base_capture_run_id,
            settings_revision,
            settings_fingerprint,
            family,
            &mut capture,
        )?;
    }
    if !recorded_order {
        capture.records.sort_by_key(record_order);
    }
    Ok(capture)
}

fn read_run(
    run: &Path,
    base_capture_run_id: Option<&BaseCaptureRunId>,
    settings_revision: u64,
    settings_fingerprint: u64,
    family: ObservationFamily,
    capture: &mut ObservationFamilyCapture,
) -> Result<(), String> {
    let completion_path = run.join("COMPLETE.json");
    if !completion_path.exists() {
        return Err(format!("incomplete observation run: {}", run.display()));
    }
    let completion: ObservationCompletion =
        serde_json::from_slice(&fs::read(&completion_path).map_err(|error| error.to_string())?)
            .map_err(|error| error.to_string())?;
    validate_completion(
        &completion,
        run,
        base_capture_run_id,
        settings_revision,
        settings_fingerprint,
        family,
    )?;
    let mut paths = fs::read_dir(run)
        .map_err(|error| error.to_string())?
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| {
            path.file_name()
                .is_some_and(|name| name.to_string_lossy().ends_with(".manifest.json"))
        })
        .collect::<Vec<_>>();
    paths.sort();
    if paths.len() as u64 != completion.segment_count {
        return Err("observation completion segment count mismatch".to_owned());
    }
    let mut root_hash = Sha256::new();
    let mut run_rows = 0_u64;
    for path in paths {
        let manifest_bytes = fs::read(&path).map_err(|error| error.to_string())?;
        root_hash.update(format!("{:x}", Sha256::digest(&manifest_bytes)).as_bytes());
        let manifest: ObservationSegmentManifest =
            serde_json::from_slice(&manifest_bytes).map_err(|error| error.to_string())?;
        validate_manifest(&manifest, &completion)?;
        let segment_bytes =
            fs::read(run.join(&manifest.segment_file)).map_err(|error| error.to_string())?;
        if format!("{:x}", Sha256::digest(&segment_bytes)) != manifest.checksum_sha256 {
            return Err(format!(
                "observation checksum mismatch: {}",
                manifest.segment_file
            ));
        }
        let rows = decode_segment(&segment_bytes)?;
        if rows.len() != manifest.row_count {
            return Err("observation row count mismatch".to_owned());
        }
        for row in &rows {
            let source = row.observation.header.sample.source;
            if row.observation.header.family != family
                || source.settings_revision != settings_revision
                || source.settings_fingerprint != settings_fingerprint
            {
                return Err("observation record identity mismatch".to_owned());
            }
        }
        run_rows = run_rows.saturating_add(rows.len() as u64);
        capture.records.extend(rows);
        capture.losses.extend(manifest.losses);
        capture
            .historical_dispositions
            .extend(manifest.historical_dispositions);
        capture.lineage_overflow = capture
            .lineage_overflow
            .saturating_add(manifest.lineage_overflow);
        capture.duplicate_disposition_overflow = capture
            .duplicate_disposition_overflow
            .saturating_add(manifest.duplicate_disposition_overflow);
        capture.changed_tuple_disposition_overflow = capture
            .changed_tuple_disposition_overflow
            .saturating_add(manifest.changed_tuple_disposition_overflow);
        capture.temporal_regression_disposition_overflow = capture
            .temporal_regression_disposition_overflow
            .saturating_add(manifest.temporal_regression_disposition_overflow);
        capture.settings_mismatch_disposition_overflow = capture
            .settings_mismatch_disposition_overflow
            .saturating_add(manifest.settings_mismatch_disposition_overflow);
    }
    if run_rows != completion.row_count
        || format!("{:x}", root_hash.finalize()) != completion.manifest_root_sha256
    {
        return Err("observation completion root mismatch".to_owned());
    }
    Ok(())
}

pub(super) fn record_order(value: &ObservationRecord) -> (u64, u64, u16, u64, (u8, u64)) {
    let header = value.observation.header;
    (
        header.sample.receive_time_us,
        header.sample.event_time_us,
        header.family.code(),
        header.sample.source.source_generation,
        value.ordering_key(),
    )
}

#[cfg(test)]
pub(super) fn record_order_for_test(value: &ObservationRecord) -> (u64, u64, u16, u64, (u8, u64)) {
    record_order(value)
}

/// Private offline reader retaining verified file order; public readers stay sorted.
pub(crate) fn read_observation_family_recorded(
    root: &Path,
    base_capture_run_id: &BaseCaptureRunId,
    settings_revision: u64,
    settings_fingerprint: u64,
    family: ObservationFamily,
) -> Result<ObservationFamilyCapture, String> {
    let family_root = ObservationRecorderSet::family_root(
        root,
        settings_revision,
        settings_fingerprint,
        base_capture_run_id,
        family,
    );
    read_family_root(
        &family_root,
        Some(base_capture_run_id),
        settings_revision,
        settings_fingerprint,
        family,
        true,
    )
}
