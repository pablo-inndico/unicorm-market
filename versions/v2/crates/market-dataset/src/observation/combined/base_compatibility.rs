//! Offline base capability; old typed data never gains missing semantic policy.
use crate::{
    CompatibleDatasetSegment, DatasetRecord, SegmentManifest,
    capture_run::verified_completion,
    observation::{BaseCaptureRunId, ObservationReplayError},
    read_compatible_segment,
};
use sha2::{Digest, Sha256};
use std::{
    fs,
    path::{Path, PathBuf},
};
use v2_runtime_core::SharedSettingsSnapshot;

/// Integrity and semantic capabilities are deliberately separate.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BaseReplayDisposition {
    VerifiedSchema3,
    ReadableSchema2DatasetOnly,
}

pub(super) fn read(
    run: &Path,
    settings: &SharedSettingsSnapshot,
) -> Result<(BaseCaptureRunId, Vec<DatasetRecord>, BaseReplayDisposition), ObservationReplayError> {
    let completion = verified_completion(run).map_err(|e| failure(run, e))?;
    let mut manifests = Vec::new();
    for entry in fs::read_dir(run).map_err(|e| failure(run, e.to_string()))? {
        let path = entry.map_err(|e| failure(run, e.to_string()))?.path();
        if path
            .file_name()
            .is_some_and(|n| n.to_string_lossy().ends_with(".manifest.json"))
        {
            let bytes = fs::read(&path).map_err(|e| failure(&path, e.to_string()))?;
            let manifest: SegmentManifest =
                serde_json::from_slice(&bytes).map_err(|e| failure(&path, e.to_string()))?;
            let present = if manifest.schema_version == 2 {
                let value: serde_json::Value =
                    serde_json::from_slice(&bytes).map_err(|e| failure(&path, e.to_string()))?;
                (
                    value.get("settings_revision").is_some(),
                    value.get("settings_fingerprint").is_some(),
                )
            } else {
                (true, true)
            };
            manifests.push((path, manifest, present));
        }
    }
    manifests.sort_by(|a, b| a.0.cmp(&b.0));
    if manifests.is_empty() {
        return Err(failure(run, "base capture has no complete segments"));
    }
    if manifests.iter().all(|(_, m, _)| m.schema_version == 3) {
        return crate::observation::replay::read_verified_base(run)
            .map(|(id, rows)| (id, rows, BaseReplayDisposition::VerifiedSchema3));
    }
    if let Some((path, _, _)) = manifests.iter().find(|(_, m, _)| m.schema_version != 2) {
        return Err(failure(path, "unsupported or mixed base dataset schemas"));
    }
    let id = BaseCaptureRunId::new(completion.capture_run_id).map_err(|e| failure(run, e))?;
    let mut rows = Vec::new();
    for (path, manifest, present) in manifests {
        rows.extend(legacy_segment(
            run, &path, &manifest, present, &id, settings,
        )?);
    }
    Ok((id, rows, BaseReplayDisposition::ReadableSchema2DatasetOnly))
}

fn legacy_segment(
    run: &Path,
    path: &Path,
    m: &SegmentManifest,
    present: (bool, bool),
    id: &BaseCaptureRunId,
    settings: &SharedSettingsSnapshot,
) -> Result<Vec<DatasetRecord>, ObservationReplayError> {
    let identity = (m.source_revision, m.source_fingerprint);
    // These values are stored legacy provenance, never substituted current policy.
    let declared = match present {
        (false, false) => identity,
        (true, true) => (m.settings_revision, m.settings_fingerprint),
        _ => {
            return Err(failure(
                path,
                "partially declared schema2 Settings identity",
            ));
        }
    };
    if m.capture_run_id != id.as_str()
        || declared != identity
        || identity != (settings.revision(), settings.fingerprint())
    {
        return Err(failure(
            path,
            "schema2 stored Settings/linkage identity mismatch",
        ));
    }
    if m.payload_schema != "typed-market-payload-v2"
        || !m.complete
        || m.incomplete_reason.is_some()
        || !m.loss_ranges.is_empty()
        || m.sequence_gaps != 0
    {
        return Err(failure(
            path,
            "unsupported payload or incomplete/loss-bearing schema2 segment",
        ));
    }
    let [feature] = m.feature_versions.as_slice() else {
        return Err(failure(
            path,
            "schema2 requires exactly one recorded manifest feature identity",
        ));
    };
    let name = Path::new(&m.parquet_file);
    if name.components().count() != 1 || name.extension().is_none_or(|s| s != "parquet") {
        return Err(failure(path, "invalid schema2 segment filename"));
    }
    let parquet = run.join(name);
    let bytes = fs::read(&parquet).map_err(|e| failure(&parquet, e.to_string()))?;
    if format!("{:x}", Sha256::digest(bytes)) != m.checksum_sha256 {
        return Err(failure(&parquet, "schema2 parquet checksum mismatch"));
    }
    let CompatibleDatasetSegment::LegacyTypedV2(rows) =
        read_compatible_segment(&parquet, 2, &m.feature_versions)
            .map_err(|e| failure(&parquet, e))?
    else {
        return Err(failure(
            &parquet,
            "schema2 compatibility reader returned a different schema",
        ));
    };
    if rows.len() != m.row_count {
        return Err(failure(&parquet, "schema2 row count differs from manifest"));
    }
    for (index, row) in rows.iter().enumerate() {
        if row.schema_version != 2
            || row.payload_schema != m.payload_schema
            || &row.feature_version != feature
            || (row.source_revision, row.source_fingerprint) != identity
            || (m.measurement_schema_version != 0
                && row.measurement_schema_version != m.measurement_schema_version)
            || !m.sources.contains(&row.source)
            || !m.source_generations.contains(&row.source_generation)
            || !(m.event_time_min_us..=m.event_time_max_us).contains(&row.event_time_us)
            || !(m.receive_time_min_us..=m.receive_time_max_us).contains(&row.receive_time_us)
            || row.sequence_first > row.sequence
            || row.loss_count != 0
            || row.loss_stage.is_some()
            || (row.record_type == "normalized_market_event"
                && row.instrument != settings.pair().as_str())
        {
            return Err(failure(
                &PathBuf::from(format!("{}#row-{}", parquet.display(), index + 1)),
                "schema2 row identity, range or loss metadata differs from its manifest",
            ));
        }
    }
    Ok(rows)
}

fn failure(path: &Path, reason: impl Into<String>) -> ObservationReplayError {
    ObservationReplayError {
        first_divergent_input: path.display().to_string(),
        reason: reason.into(),
    }
}
