use std::{
    collections::VecDeque,
    fs,
    io::Write,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use super::{RPI_DEPTH_SEGMENT_SCHEMA_VERSION, RpiDepthRecord};
use crate::observation::BaseCaptureRunId;

// WRITER_PROBE_TEST_BEGIN
#[cfg(any(test, feature = "continuation-file-test-support"))]
use super::writer_probe::{self, RpiDepthWriterProbe as Probe, RpiDepthWriterStage as Stage};
// WRITER_PROBE_TEST_END

pub(crate) const RPI_CAPTURE_SCHEMA_VERSION: u32 = 1;

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RpiDepthRecorderLossCause {
    ItemLimit,
    ByteLimit,
    Disconnected,
    StaleSettings,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct RpiDepthRecorderLossLineage {
    pub cause: RpiDepthRecorderLossCause,
    pub source_generation: u64,
    pub apply_ordinal: u64,
    pub expected_previous_u: Option<u64>,
    pub observed_pu: Option<u64>,
    pub observed_first_u: Option<u64>,
    pub observed_final_u: Option<u64>,
    pub snapshot_update_id: Option<u64>,
    pub transport_receive_time_us: u64,
    pub admission_time_us: u64,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct RpiDepthSegmentManifest {
    pub schema_version: u32,
    pub record_schema_version: u32,
    pub capture_run_id: String,
    pub base_capture_run_id: String,
    pub segment_id: u64,
    pub segment_file: String,
    pub settings_revision: u64,
    pub settings_fingerprint: u64,
    pub row_count: usize,
    pub segment_bytes: usize,
    pub admission_time_min_us: u64,
    pub admission_time_max_us: u64,
    pub checksum_sha256: String,
    pub complete: bool,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct RpiDepthCompletion {
    pub schema_version: u32,
    pub record_schema_version: u32,
    pub capture_run_id: String,
    pub base_capture_run_id: String,
    pub settings_revision: u64,
    pub settings_fingerprint: u64,
    pub segment_count: u64,
    pub row_count: u64,
    pub retention_truncated: bool,
    pub losses: Vec<RpiDepthRecorderLossLineage>,
    pub lineage_overflow: u64,
    pub manifest_root_sha256: String,
    pub complete: bool,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RpiDepthCapture {
    pub base_capture_run_id: BaseCaptureRunId,
    pub records: Vec<RpiDepthRecord>,
    pub losses: Vec<RpiDepthRecorderLossLineage>,
    pub lineage_overflow: u64,
    pub segment_count: u64,
    pub retention_truncated: bool,
}

pub(crate) struct RpiSegmentArtifact {
    pub data: PathBuf,
    pub manifest: PathBuf,
    pub manifest_hash: String,
    pub rows: usize,
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn write_segment_manifest(
    run_root: &Path,
    run_id: &str,
    base: &BaseCaptureRunId,
    revision: u64,
    fingerprint: u64,
    segment_id: u64,
    row_count: usize,
    admission_bounds: (u64, u64),
    bytes: &[u8],
    // WRITER_PROBE_TEST_BEGIN
    #[cfg(any(test, feature = "continuation-file-test-support"))] probe: Option<&Probe>,
    // WRITER_PROBE_TEST_END
) -> Result<RpiSegmentArtifact, String> {
    let data_name = format!("segment-{segment_id:020}.rpi");
    let data = run_root.join(&data_name);
    write_atomic(
        &data,
        bytes,
        // WRITER_PROBE_TEST_BEGIN
        #[cfg(any(test, feature = "continuation-file-test-support"))]
        probe,
        #[cfg(any(test, feature = "continuation-file-test-support"))]
        [Stage::DataWrite, Stage::DataSync, Stage::DataPublish],
        // WRITER_PROBE_TEST_END
    )?;
    // WRITER_PROBE_TEST_BEGIN
    #[cfg(any(test, feature = "continuation-file-test-support"))]
    let build_probe = writer_probe::span(probe, Stage::ManifestBuild);
    // WRITER_PROBE_TEST_END

    let (minimum, maximum) = admission_bounds;
    let manifest = RpiDepthSegmentManifest {
        schema_version: RPI_CAPTURE_SCHEMA_VERSION,
        record_schema_version: RPI_DEPTH_SEGMENT_SCHEMA_VERSION,
        capture_run_id: run_id.to_owned(),
        base_capture_run_id: base.as_str().to_owned(),
        segment_id,
        segment_file: data_name,
        settings_revision: revision,
        settings_fingerprint: fingerprint,
        row_count,
        segment_bytes: bytes.len(),
        admission_time_min_us: minimum,
        admission_time_max_us: maximum,
        checksum_sha256: format!("{:x}", Sha256::digest(bytes)),
        complete: true,
    };
    let encoded = serde_json::to_vec(&manifest).map_err(|error| error.to_string())?;

    // WRITER_PROBE_TEST_BEGIN
    #[cfg(any(test, feature = "continuation-file-test-support"))]
    if let Some(probe) = build_probe {
        probe.succeed();
    }
    // WRITER_PROBE_TEST_END
    let path = run_root.join(format!("segment-{segment_id:020}.manifest.json"));
    write_atomic(
        &path,
        &encoded,
        // WRITER_PROBE_TEST_BEGIN
        #[cfg(any(test, feature = "continuation-file-test-support"))]
        probe,
        #[cfg(any(test, feature = "continuation-file-test-support"))]
        [
            Stage::ManifestWrite,
            Stage::ManifestSync,
            Stage::ManifestPublish,
        ],
        // WRITER_PROBE_TEST_END
    )?;
    Ok(RpiSegmentArtifact {
        data,
        manifest: path,
        manifest_hash: format!("{:x}", Sha256::digest(encoded)),
        rows: row_count,
    })
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn write_completion(
    run_root: &Path,
    run_id: &str,
    base: &BaseCaptureRunId,
    revision: u64,
    fingerprint: u64,
    retained: &VecDeque<RpiSegmentArtifact>,
    retention_truncated: bool,
    losses: Vec<RpiDepthRecorderLossLineage>,
    lineage_overflow: u64,
    // WRITER_PROBE_TEST_BEGIN
    #[cfg(any(test, feature = "continuation-file-test-support"))] probe: Option<&Probe>,
    // WRITER_PROBE_TEST_END
) -> Result<(), String> {
    let mut root_hash = Sha256::new();
    for artifact in retained {
        root_hash.update(artifact.manifest_hash.as_bytes());
    }
    let completion = RpiDepthCompletion {
        schema_version: RPI_CAPTURE_SCHEMA_VERSION,
        record_schema_version: RPI_DEPTH_SEGMENT_SCHEMA_VERSION,
        capture_run_id: run_id.to_owned(),
        base_capture_run_id: base.as_str().to_owned(),
        settings_revision: revision,
        settings_fingerprint: fingerprint,
        segment_count: retained.len() as u64,
        row_count: retained.iter().map(|artifact| artifact.rows as u64).sum(),
        retention_truncated,
        losses,
        lineage_overflow,
        manifest_root_sha256: format!("{:x}", root_hash.finalize()),
        complete: true,
    };
    write_atomic(
        &run_root.join("COMPLETE.json"),
        &serde_json::to_vec(&completion).map_err(|error| error.to_string())?,
        // WRITER_PROBE_TEST_BEGIN
        #[cfg(any(test, feature = "continuation-file-test-support"))]
        probe,
        #[cfg(any(test, feature = "continuation-file-test-support"))]
        [
            Stage::CompletionWrite,
            Stage::CompletionSync,
            Stage::CompletionPublish,
        ],
        // WRITER_PROBE_TEST_END
    )
}

pub(crate) fn family_root(
    root: &Path,
    revision: u64,
    fingerprint: u64,
    base: &BaseCaptureRunId,
) -> PathBuf {
    root.join(format!("settings-{revision}-{fingerprint:016x}"))
        .join(format!("base-{}", base.as_str()))
        .join("rpi-depth")
}

fn write_atomic(
    path: &Path,
    bytes: &[u8],
    // WRITER_PROBE_TEST_BEGIN
    #[cfg(any(test, feature = "continuation-file-test-support"))] probe: Option<&Probe>,
    // WRITER_PROBE_TEST_END

    // WRITER_PROBE_TEST_BEGIN
    #[cfg(any(test, feature = "continuation-file-test-support"))] stages: [Stage; 3],
    // WRITER_PROBE_TEST_END
) -> Result<(), String> {
    // WRITER_PROBE_TEST_BEGIN
    #[cfg(any(test, feature = "continuation-file-test-support"))]
    let write_probe = writer_probe::span(probe, stages[0]);
    // WRITER_PROBE_TEST_END

    let temporary = path.with_extension("partial");
    let mut file = fs::File::create(&temporary).map_err(|error| error.to_string())?;
    file.write_all(bytes).map_err(|error| error.to_string())?;

    // WRITER_PROBE_TEST_BEGIN
    #[cfg(any(test, feature = "continuation-file-test-support"))]
    if let Some(probe) = write_probe {
        probe.succeed();
    }
    // WRITER_PROBE_TEST_END

    // WRITER_PROBE_TEST_BEGIN
    #[cfg(any(test, feature = "continuation-file-test-support"))]
    let sync_probe = writer_probe::span(probe, stages[1]);
    // WRITER_PROBE_TEST_END
    file.sync_all().map_err(|error| error.to_string())?;
    // WRITER_PROBE_TEST_BEGIN
    #[cfg(any(test, feature = "continuation-file-test-support"))]
    if let Some(probe) = sync_probe {
        probe.succeed();
    }
    // WRITER_PROBE_TEST_END

    // WRITER_PROBE_TEST_BEGIN
    #[cfg(any(test, feature = "continuation-file-test-support"))]
    let publish_probe = writer_probe::span(probe, stages[2]);
    // WRITER_PROBE_TEST_END

    let result = fs::rename(temporary, path).map_err(|error| error.to_string());
    // WRITER_PROBE_TEST_BEGIN
    #[cfg(any(test, feature = "continuation-file-test-support"))]
    if result.is_ok() {
        if let Some(probe) = publish_probe {
            probe.succeed();
        }
    }
    // WRITER_PROBE_TEST_END
    result
}
