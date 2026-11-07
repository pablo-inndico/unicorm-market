use std::{fs, path::Path};

use sha2::{Digest, Sha256};

use crate::{
    DATASET_PAYLOAD_SCHEMA, DATASET_SCHEMA_VERSION, SegmentManifest,
    capture_run::verified_completion,
    parquet_read::read_current_rows,
    semantic_replay::{SemanticReplaySummary, SemanticReplayer},
};

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ReplayIntegrity {
    pub verified_segments: u64,
    pub verified_rows: u64,
    pub complete: bool,
    pub first_divergent_input: Option<String>,
    pub reason: Option<String>,
    pub book_checksum: Option<u64>,
    pub accepted_sequence: Option<u64>,
    pub source_generation: Option<u64>,
    pub context_last_sample_index: Option<u64>,
    pub context_expected_samples: Option<u64>,
    pub context_observed_samples: Option<u64>,
    pub evidence_authority_fingerprint: Option<u64>,
}

/// Verifies immutable publication, schema identity, checksum and manifest loss.
/// Semantic replay may proceed only when this gate is complete.
pub fn verify_capture_run(run_root: &Path) -> ReplayIntegrity {
    if let Err(reason) = verified_completion(run_root) {
        return failure(&format!("capture completion marker: {reason}"), None);
    }
    let Ok(entries) = fs::read_dir(run_root) else {
        return failure("capture run is unreadable", None);
    };
    let mut manifests = entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| {
            path.file_name()
                .is_some_and(|name| name.to_string_lossy().ends_with(".manifest.json"))
        })
        .collect::<Vec<_>>();
    manifests.sort();
    if manifests.is_empty() {
        return failure("capture run has no complete segments", None);
    }
    let mut verified_segments = 0_u64;
    let mut verified_rows = 0_u64;
    let mut replay = SemanticReplayer::default();
    for path in manifests {
        let name = path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .to_string();
        let manifest: SegmentManifest = match fs::read(&path)
            .map_err(|error| error.to_string())
            .and_then(|bytes| serde_json::from_slice(&bytes).map_err(|error| error.to_string()))
        {
            Ok(value) => value,
            Err(reason) => return failure(&reason, Some(name)),
        };
        if manifest.schema_version != DATASET_SCHEMA_VERSION
            || manifest.payload_schema != DATASET_PAYLOAD_SCHEMA
        {
            return failure("unsupported dataset schema", Some(name));
        }
        let parquet = run_root.join(&manifest.parquet_file);
        let bytes = match fs::read(&parquet) {
            Ok(value) => value,
            Err(error) => return failure(&error.to_string(), Some(manifest.parquet_file)),
        };
        let checksum = format!("{:x}", Sha256::digest(bytes));
        if checksum != manifest.checksum_sha256 {
            return failure("parquet checksum mismatch", Some(manifest.parquet_file));
        }
        let rows = match read_current_rows(&parquet) {
            Ok(rows) => rows,
            Err(reason) => return failure(&reason, Some(manifest.parquet_file)),
        };
        if rows.len() != manifest.row_count {
            return failure(
                "parquet row count differs from manifest",
                Some(manifest.parquet_file),
            );
        }
        for (offset, row) in rows.iter().enumerate() {
            if let Err(error) = replay.apply(row, verified_rows as usize + offset + 1) {
                return failure(
                    &format!("semantic replay failed: {}", error.reason),
                    Some(format!("{}#row-{}", manifest.parquet_file, offset + 1)),
                );
            }
        }
        if !manifest.complete || !manifest.loss_ranges.is_empty() {
            return failure(
                manifest
                    .incomplete_reason
                    .as_deref()
                    .unwrap_or("manifest contains loss lineage"),
                Some(name),
            );
        }
        verified_segments = verified_segments.saturating_add(1);
        verified_rows = verified_rows.saturating_add(manifest.row_count as u64);
    }
    let summary = match replay.finish(verified_rows as usize) {
        Ok(summary) => summary,
        Err(error) => {
            return failure(
                &format!("semantic replay failed: {}", error.reason),
                Some(format!("capture#row-{}", error.row)),
            );
        }
    };
    success(verified_segments, verified_rows, summary)
}

fn success(
    verified_segments: u64,
    verified_rows: u64,
    summary: SemanticReplaySummary,
) -> ReplayIntegrity {
    ReplayIntegrity {
        verified_segments,
        verified_rows,
        complete: true,
        first_divergent_input: None,
        reason: None,
        book_checksum: summary.book_checksum,
        accepted_sequence: summary.accepted_sequence,
        source_generation: summary.source_generation,
        context_last_sample_index: summary.context_last_sample_index,
        context_expected_samples: summary.context_expected_samples,
        context_observed_samples: summary.context_observed_samples,
        evidence_authority_fingerprint: summary.evidence_authority_fingerprint,
    }
}

fn failure(reason: &str, input: Option<String>) -> ReplayIntegrity {
    ReplayIntegrity {
        verified_segments: 0,
        verified_rows: 0,
        complete: false,
        first_divergent_input: input,
        reason: Some(reason.to_owned()),
        book_checksum: None,
        accepted_sequence: None,
        source_generation: None,
        context_last_sample_index: None,
        context_expected_samples: None,
        context_observed_samples: None,
        evidence_authority_fingerprint: None,
    }
}
