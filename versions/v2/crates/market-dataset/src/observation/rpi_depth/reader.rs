use std::{
    fs,
    path::{Path, PathBuf},
};

use sha2::{Digest, Sha256};

use super::{
    RpiDepthCapture, RpiDepthCompletion, RpiDepthRecord, RpiDepthSegmentManifest,
    decode_rpi_depth_segment,
    manifest::family_root,
    record_identity,
    validation::{validate_completion, validate_manifest},
};
use crate::observation::BaseCaptureRunId;

const MAX_RPI_SEGMENT_BYTES: usize = 8 * 1024 * 1024;
const MAX_COMPLETION_BYTES: usize = 256 * 1024;
const MAX_MANIFEST_BYTES: usize = 64 * 1024;

pub fn read_rpi_depth_capture(
    root: &Path,
    base: &BaseCaptureRunId,
    revision: u64,
    fingerprint: u64,
) -> Result<RpiDepthCapture, String> {
    let family = family_root(root, revision, fingerprint, base);
    if !family.exists() {
        return Ok(empty_capture(base));
    }
    let mut runs = paths_matching(&family, |path| path.is_dir())?;
    if runs.len() != 1 {
        return Err(format!(
            "ambiguous RPI companion runs: {}",
            family.display()
        ));
    }
    read_run_artifacts(&runs.remove(0), base, revision, fingerprint)
}

pub(crate) fn read_run_artifacts(
    run: &Path,
    base: &BaseCaptureRunId,
    revision: u64,
    fingerprint: u64,
) -> Result<RpiDepthCapture, String> {
    let completion_path = run.join("COMPLETE.json");
    if !completion_path.exists() {
        return Err(format!("incomplete RPI companion run: {}", run.display()));
    }
    let completion: RpiDepthCompletion =
        serde_json::from_slice(&read_bounded(&completion_path, MAX_COMPLETION_BYTES)?)
            .map_err(|error| error.to_string())?;
    validate_completion(&completion, run, base, revision, fingerprint)?;
    validate_losses(&completion)?;
    let paths = paths_matching(run, |path| {
        path.to_string_lossy().ends_with(".manifest.json")
    })?;
    if paths.len() as u64 != completion.segment_count {
        return Err("RPI completion segment count mismatch".to_owned());
    }
    let (records, root_hash) = read_segments(run, &paths, &completion)?;
    if records.len() as u64 != completion.row_count || root_hash != completion.manifest_root_sha256
    {
        return Err("RPI completion root mismatch".to_owned());
    }
    Ok(RpiDepthCapture {
        base_capture_run_id: base.clone(),
        records,
        losses: completion.losses,
        lineage_overflow: completion.lineage_overflow,
        segment_count: completion.segment_count,
        retention_truncated: completion.retention_truncated,
    })
}

fn read_segments(
    run: &Path,
    paths: &[PathBuf],
    completion: &RpiDepthCompletion,
) -> Result<(Vec<RpiDepthRecord>, String), String> {
    let mut root_hash = Sha256::new();
    let mut records = Vec::new();
    let mut previous_id = None;
    for path in paths {
        let manifest_bytes = read_bounded(path, MAX_MANIFEST_BYTES)?;
        root_hash.update(format!("{:x}", Sha256::digest(&manifest_bytes)).as_bytes());
        let manifest: RpiDepthSegmentManifest =
            serde_json::from_slice(&manifest_bytes).map_err(|error| error.to_string())?;
        validate_manifest(&manifest, completion)?;
        validate_segment_identity(path, &manifest, previous_id)?;
        let bytes =
            fs::read(run.join(&manifest.segment_file)).map_err(|error| error.to_string())?;
        validate_bytes(&bytes, &manifest)?;
        let rows = decode_rpi_depth_segment(&bytes, MAX_RPI_SEGMENT_BYTES)?;
        validate_rows(&rows, &manifest, completion)?;
        previous_id = Some(manifest.segment_id);
        records.extend(rows);
    }
    Ok((records, format!("{:x}", root_hash.finalize())))
}

fn validate_segment_identity(
    path: &Path,
    manifest: &RpiDepthSegmentManifest,
    previous_id: Option<u64>,
) -> Result<(), String> {
    let expected_data = format!("segment-{:020}.rpi", manifest.segment_id);
    let expected_manifest = format!("segment-{:020}.manifest.json", manifest.segment_id);
    if manifest.segment_id == 0
        || previous_id.is_some_and(|value| manifest.segment_id != value + 1)
        || manifest.segment_file != expected_data
        || path.file_name().and_then(|value| value.to_str()) != Some(&expected_manifest)
    {
        return Err("invalid RPI segment identity or order".to_owned());
    }
    Ok(())
}

fn validate_bytes(bytes: &[u8], manifest: &RpiDepthSegmentManifest) -> Result<(), String> {
    if bytes.len() != manifest.segment_bytes
        || format!("{:x}", Sha256::digest(bytes)) != manifest.checksum_sha256
    {
        return Err(format!("RPI checksum mismatch: {}", manifest.segment_file));
    }
    Ok(())
}

fn validate_rows(
    rows: &[RpiDepthRecord],
    manifest: &RpiDepthSegmentManifest,
    completion: &RpiDepthCompletion,
) -> Result<(), String> {
    if rows.len() != manifest.row_count
        || admission_bounds(rows)
            != (
                manifest.admission_time_min_us,
                manifest.admission_time_max_us,
            )
    {
        return Err("RPI row count or admission bounds mismatch".to_owned());
    }
    if rows.iter().filter_map(record_identity).any(|identity| {
        identity.settings_revision != completion.settings_revision
            || identity.settings_fingerprint != completion.settings_fingerprint
    }) {
        return Err("RPI record Settings identity mismatch".to_owned());
    }
    Ok(())
}

fn admission_bounds(rows: &[RpiDepthRecord]) -> (u64, u64) {
    let mut values = rows.iter().map(|record| match record {
        RpiDepthRecord::Observation(v2_market_observation::RpiDepthObservation::Snapshot(
            value,
        )) => value.admission_time_us,
        RpiDepthRecord::Observation(v2_market_observation::RpiDepthObservation::Delta(value)) => {
            value.admission_time_us
        }
        RpiDepthRecord::Loss(value) => value.admission_time_us,
        RpiDepthRecord::Generation(value) => value.transition_time_us,
        RpiDepthRecord::Quality(value) => value.measured_at_us,
    });
    let Some(first) = values.next() else {
        return (0, 0);
    };
    values.fold((first, first), |(min, max), value| {
        (min.min(value), max.max(value))
    })
}

fn validate_losses(value: &RpiDepthCompletion) -> Result<(), String> {
    if value.losses.iter().any(|loss| {
        loss.source_generation == 0 || loss.transport_receive_time_us > loss.admission_time_us
    }) {
        Err("invalid RPI recorder loss lineage".to_owned())
    } else {
        Ok(())
    }
}

fn empty_capture(base: &BaseCaptureRunId) -> RpiDepthCapture {
    RpiDepthCapture {
        base_capture_run_id: base.clone(),
        records: Vec::new(),
        losses: Vec::new(),
        lineage_overflow: 0,
        segment_count: 0,
        retention_truncated: false,
    }
}

fn paths_matching(root: &Path, predicate: impl Fn(&Path) -> bool) -> Result<Vec<PathBuf>, String> {
    let mut values = fs::read_dir(root)
        .map_err(|error| error.to_string())?
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| predicate(path))
        .collect::<Vec<_>>();
    values.sort();
    Ok(values)
}

fn read_bounded(path: &Path, max_bytes: usize) -> Result<Vec<u8>, String> {
    if fs::metadata(path).map_err(|error| error.to_string())?.len() > max_bytes as u64 {
        return Err(format!("oversized RPI artifact: {}", path.display()));
    }
    fs::read(path).map_err(|error| error.to_string())
}
