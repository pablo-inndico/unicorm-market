use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::VecDeque,
    fs,
    io::Write,
    path::{Path, PathBuf},
    sync::atomic::Ordering,
};
use v2_market_observation::ObservationFamily;
use v2_runtime_core::SharedSettingsSnapshot;

use super::{
    BaseCaptureRunId, HistoricalOpenInterestDisposition, ObservationRecord, RecorderStatus,
    encode_segment,
};

mod lineage;
mod metadata;
#[cfg(test)]
mod metadata_spec;
mod worker;
pub use lineage::{HistoricalOpenInterestLossTuple, ObservationLossCause, ObservationLossLineage};
use metadata::{
    combined_receive_boundary, commit_causal_dispositions, commit_causal_losses,
    commit_counter_prefix, receive_boundary, snapshot_causal_dispositions, snapshot_causal_losses,
};
pub(super) use worker::run_worker;

pub(crate) const OBSERVATION_SEGMENT_SCHEMA_VERSION: u32 = 2;
pub(crate) const LEGACY_OBSERVATION_SEGMENT_SCHEMA_VERSION: u32 = 1;

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ObservationSegmentManifest {
    pub schema_version: u32,
    pub observation_schema_version: u32,
    pub capture_run_id: String,
    #[serde(default)]
    pub base_capture_run_id: String,
    pub segment_id: u64,
    pub segment_file: String,
    pub family_code: u16,
    pub settings_revision: u64,
    pub settings_fingerprint: u64,
    pub row_count: usize,
    pub receive_time_min_us: u64,
    pub receive_time_max_us: u64,
    pub losses: Vec<ObservationLossLineage>,
    pub lineage_overflow: u64,
    #[serde(default)]
    pub historical_dispositions: Vec<HistoricalOpenInterestDisposition>,
    #[serde(default)]
    pub duplicate_disposition_overflow: u64,
    #[serde(default)]
    pub changed_tuple_disposition_overflow: u64,
    #[serde(default)]
    pub temporal_regression_disposition_overflow: u64,
    #[serde(default)]
    pub settings_mismatch_disposition_overflow: u64,
    pub checksum_sha256: String,
    pub complete: bool,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ObservationCompletion {
    pub schema_version: u32,
    pub observation_schema_version: u32,
    pub capture_run_id: String,
    #[serde(default)]
    pub base_capture_run_id: String,
    pub family_code: u16,
    pub settings_revision: u64,
    pub settings_fingerprint: u64,
    pub segment_count: u64,
    pub row_count: u64,
    pub manifest_root_sha256: String,
    pub complete: bool,
}

struct SegmentArtifact {
    data: PathBuf,
    manifest: PathBuf,
    manifest_hash: String,
    rows: usize,
}

#[allow(clippy::too_many_arguments)]
fn flush_segment(
    run_root: &Path,
    run_id: &str,
    base_capture_run_id: &BaseCaptureRunId,
    family: ObservationFamily,
    settings: &SharedSettingsSnapshot,
    status: &RecorderStatus,
    buffer: &mut Vec<ObservationRecord>,
    retained: &mut VecDeque<SegmentArtifact>,
    segment_id: u64,
    retention_segments: usize,
) -> Result<(), String> {
    // Keep every row and metadata prefix live until both canonical directory
    // entries are durable. A retry after any write failure therefore observes
    // the exact same causal batch instead of silently losing audit evidence.
    let rows = buffer.clone();
    let market_records = rows
        .iter()
        .filter(|row| {
            matches!(
                row.observation.header.data_class,
                v2_market_observation::DataClass::DirectMarketEvent
                    | v2_market_observation::DataClass::ProviderAggregateSample
            )
        })
        .count();
    let bytes = encode_segment(&rows)?;
    let data_name = format!("segment-{segment_id:020}.obs");
    let data = run_root.join(&data_name);
    write_atomic(&data, &bytes)?;
    let causal_boundary = receive_boundary(&rows, false);
    let take_all_metadata = rows.is_empty();
    let (losses, loss_snapshot_len) =
        snapshot_causal_losses(status, causal_boundary, take_all_metadata)?;
    let (historical_dispositions, disposition_snapshot_len) =
        snapshot_causal_dispositions(status, causal_boundary, take_all_metadata)?;
    let lineage_overflow = status.lineage_overflow.load(Ordering::Acquire);
    let disposition_overflow: [u64; 4] =
        std::array::from_fn(|index| status.disposition_overflow[index].load(Ordering::Acquire));
    let receive_time_min_us =
        combined_receive_boundary(&rows, &losses, &historical_dispositions, true);
    let receive_time_max_us =
        combined_receive_boundary(&rows, &losses, &historical_dispositions, false);
    let manifest = ObservationSegmentManifest {
        schema_version: OBSERVATION_SEGMENT_SCHEMA_VERSION,
        observation_schema_version: v2_market_observation::OBSERVATION_SCHEMA_VERSION,
        capture_run_id: run_id.to_owned(),
        base_capture_run_id: base_capture_run_id.as_str().to_owned(),
        segment_id,
        segment_file: data_name,
        family_code: family.code(),
        settings_revision: settings.revision(),
        settings_fingerprint: settings.fingerprint(),
        row_count: rows.len(),
        receive_time_min_us,
        receive_time_max_us,
        losses,
        lineage_overflow,
        historical_dispositions,
        duplicate_disposition_overflow: disposition_overflow[0],
        changed_tuple_disposition_overflow: disposition_overflow[1],
        temporal_regression_disposition_overflow: disposition_overflow[2],
        settings_mismatch_disposition_overflow: disposition_overflow[3],
        checksum_sha256: format!("{:x}", Sha256::digest(&bytes)),
        complete: true,
    };
    let manifest_bytes = serde_json::to_vec(&manifest).map_err(|error| error.to_string())?;
    let manifest_path = run_root.join(format!("segment-{segment_id:020}.manifest.json"));
    write_atomic(&manifest_path, &manifest_bytes)?;
    commit_causal_losses(
        status,
        loss_snapshot_len,
        causal_boundary,
        take_all_metadata,
        manifest.losses.len(),
    )?;
    commit_causal_dispositions(
        status,
        disposition_snapshot_len,
        causal_boundary,
        take_all_metadata,
        manifest.historical_dispositions.len(),
    )?;
    commit_counter_prefix(&status.lineage_overflow, lineage_overflow);
    for (counter, committed) in status.disposition_overflow.iter().zip(disposition_overflow) {
        commit_counter_prefix(counter, committed);
    }
    buffer.clear();
    retained.push_back(SegmentArtifact {
        data,
        manifest: manifest_path,
        manifest_hash: format!("{:x}", Sha256::digest(&manifest_bytes)),
        rows: rows.len(),
    });
    while retained.len() > retention_segments {
        if let Some(expired) = retained.pop_front() {
            fs::remove_file(expired.data).map_err(|error| error.to_string())?;
            fs::remove_file(expired.manifest).map_err(|error| error.to_string())?;
        }
    }
    saturating_add(&status.segments, 1);
    saturating_add(&status.records, rows.len() as u64);
    saturating_add(&status.market_records, market_records as u64);
    Ok(())
}

fn saturating_add(counter: &std::sync::atomic::AtomicU64, increment: u64) {
    let _ = counter.fetch_update(Ordering::AcqRel, Ordering::Acquire, |value| {
        Some(value.saturating_add(increment))
    });
}

fn write_completion(
    run_root: &Path,
    run_id: &str,
    base_capture_run_id: &BaseCaptureRunId,
    family: ObservationFamily,
    settings: &SharedSettingsSnapshot,
    retained: &VecDeque<SegmentArtifact>,
) -> Result<(), String> {
    let mut root_hash = Sha256::new();
    for artifact in retained {
        root_hash.update(artifact.manifest_hash.as_bytes());
    }
    let completion = ObservationCompletion {
        schema_version: OBSERVATION_SEGMENT_SCHEMA_VERSION,
        observation_schema_version: v2_market_observation::OBSERVATION_SCHEMA_VERSION,
        capture_run_id: run_id.to_owned(),
        base_capture_run_id: base_capture_run_id.as_str().to_owned(),
        family_code: family.code(),
        settings_revision: settings.revision(),
        settings_fingerprint: settings.fingerprint(),
        segment_count: retained.len() as u64,
        row_count: retained.iter().map(|value| value.rows as u64).sum(),
        manifest_root_sha256: format!("{:x}", root_hash.finalize()),
        complete: true,
    };
    write_atomic(
        &run_root.join("COMPLETE.json"),
        &serde_json::to_vec(&completion).map_err(|error| error.to_string())?,
    )
}

pub(super) fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let temporary = path.with_extension("partial");
    let mut file = fs::File::create(&temporary).map_err(|error| error.to_string())?;
    file.write_all(bytes).map_err(|error| error.to_string())?;
    file.sync_all().map_err(|error| error.to_string())?;
    fs::rename(&temporary, path).map_err(|error| error.to_string())?;
    let parent = path.parent().ok_or("observation artifact has no parent")?;
    fs::File::open(parent)
        .and_then(|directory| directory.sync_all())
        .map_err(|error| error.to_string())
}
