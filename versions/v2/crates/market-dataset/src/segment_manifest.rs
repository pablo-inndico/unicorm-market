use std::collections::BTreeSet;

use crate::{
    DatasetRecord, SegmentManifest,
    continuity::{SequenceCursor, loss_ranges},
};

pub(crate) struct ManifestInput<'a> {
    pub(crate) capture_run_id: &'a str,
    pub(crate) id: u64,
    pub(crate) rows: &'a [DatasetRecord],
    pub(crate) file: &'a str,
    pub(crate) checksum: String,
    pub(crate) incomplete: Option<String>,
    pub(crate) settings_identity: (u64, u64),
}

pub(crate) fn build_manifest(
    input: ManifestInput<'_>,
    continuity: &mut SequenceCursor,
) -> SegmentManifest {
    let sources = input
        .rows
        .iter()
        .map(|row| row.source.clone())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let feature_versions = input
        .rows
        .iter()
        .map(|row| row.feature_version.clone())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let loss_ranges = loss_ranges(input.rows, continuity);
    let sequence_gaps = loss_ranges
        .iter()
        .filter(|range| range.stage == "source-sequence")
        .count() as u64;
    let known_losses = loss_ranges.iter().map(|range| range.count).sum::<u64>();
    SegmentManifest {
        capture_run_id: input.capture_run_id.to_owned(),
        segment_id: input.id,
        parquet_file: input.file.to_owned(),
        settings_revision: input.settings_identity.0,
        settings_fingerprint: input.settings_identity.1,
        schema_version: input
            .rows
            .iter()
            .map(|row| row.schema_version)
            .max()
            .unwrap_or(1),
        measurement_schema_version: input
            .rows
            .iter()
            .map(|row| row.measurement_schema_version)
            .max()
            .unwrap_or(0),
        payload_schema: input
            .rows
            .last()
            .map_or("unknown", |row| row.payload_schema.as_str())
            .to_owned(),
        feature_versions,
        sources,
        source_generations: input
            .rows
            .iter()
            .map(|row| row.source_generation)
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect(),
        event_time_min_us: input
            .rows
            .iter()
            .map(|row| row.event_time_us)
            .min()
            .unwrap_or(0),
        event_time_max_us: input
            .rows
            .iter()
            .map(|row| row.event_time_us)
            .max()
            .unwrap_or(0),
        receive_time_min_us: input
            .rows
            .iter()
            .map(|row| row.receive_time_us)
            .min()
            .unwrap_or(0),
        receive_time_max_us: input
            .rows
            .iter()
            .map(|row| row.receive_time_us)
            .max()
            .unwrap_or(0),
        row_count: input.rows.len(),
        sequence_gaps,
        loss_ranges,
        checksum_sha256: input.checksum,
        complete: input.incomplete.is_none() && known_losses == 0,
        incomplete_reason: input.incomplete.or_else(|| {
            (known_losses > 0).then(|| {
                format!("{known_losses} known losses across {sequence_gaps} sequence gaps")
            })
        }),
        source_revision: input.rows.last().map_or(0, |row| row.source_revision),
        source_fingerprint: input.rows.last().map_or(0, |row| row.source_fingerprint),
    }
}
