use std::{fs::File, path::Path};

use parquet::{
    file::{reader::FileReader, serialized_reader::SerializedFileReader},
    record::RowAccessor,
};

use crate::{
    DATASET_SCHEMA_VERSION, DatasetRecord,
    parquet_read::{as_u32, as_u64, read_current_rows, required_i64, required_string},
};

/// Finite dataset formats accepted by the V2 reader boundary.
#[derive(Clone, Debug, PartialEq)]
pub enum CompatibleDatasetSegment {
    /// Current typed schema; the only format emitted by new writers.
    Current(Vec<DatasetRecord>),
    /// Previous typed schema. Schema 2 stored its feature version in the
    /// manifest, so a segment is compatible only when exactly one is present.
    LegacyTypedV2(Vec<DatasetRecord>),
    /// Schema 1 Debug rows are inspectable but never authoritative replay input.
    LegacyDiagnosticV1(Vec<LegacyDiagnosticRecord>),
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LegacyDiagnosticRecord {
    pub sequence: u64,
    pub record_type: String,
    pub source: String,
    pub event_time_us: u64,
    pub receive_time_us: u64,
    pub measurement_schema_version: u32,
    pub source_revision: u64,
    pub source_fingerprint: u64,
    pub diagnostic_payload: String,
}

/// Reads only the declared schema set. Unknown versions fail without
/// heuristic conversion or diagnostic-text parsing.
pub fn read_compatible_segment(
    path: &Path,
    schema_version: u32,
    manifest_feature_versions: &[String],
) -> Result<CompatibleDatasetSegment, String> {
    match schema_version {
        DATASET_SCHEMA_VERSION => read_current_rows(path).map(CompatibleDatasetSegment::Current),
        2 => read_typed_v2(path, manifest_feature_versions)
            .map(CompatibleDatasetSegment::LegacyTypedV2),
        1 => read_diagnostic_v1(path).map(CompatibleDatasetSegment::LegacyDiagnosticV1),
        value => Err(format!("unsupported dataset schema {value}")),
    }
}

fn read_typed_v2(path: &Path, feature_versions: &[String]) -> Result<Vec<DatasetRecord>, String> {
    let feature_version = match feature_versions {
        [value] => value.clone(),
        _ => return Err("schema 2 requires exactly one manifest feature version".to_owned()),
    };
    let file = File::open(path).map_err(|error| error.to_string())?;
    let reader = SerializedFileReader::new(file).map_err(|error| error.to_string())?;
    reader
        .get_row_iter(None)
        .map_err(|error| error.to_string())?
        .enumerate()
        .map(|(index, row)| {
            let row = row.map_err(|error| format!("row {}: {error}", index + 1))?;
            let previous_sequence = if row.is_null(2).map_err(|error| error.to_string())? {
                None
            } else {
                Some(unsigned(&row, 2, "previous_sequence")?)
            };
            let loss_stage = required_string(&row, 16, "loss_stage")?;
            Ok(DatasetRecord {
                sequence_first: unsigned(&row, 0, "sequence_first")?,
                sequence: unsigned(&row, 1, "sequence")?,
                previous_sequence,
                source_generation: unsigned(&row, 3, "source_generation")?,
                record_type: required_string(&row, 4, "record_type")?,
                event_family: required_string(&row, 5, "event_family")?,
                instrument: required_string(&row, 6, "instrument")?,
                source: required_string(&row, 7, "source")?,
                event_time_us: unsigned(&row, 8, "event_time_us")?,
                receive_time_us: unsigned(&row, 9, "receive_time_us")?,
                schema_version: as_u32(
                    required_i64(&row, 10, "schema_version")?,
                    "schema_version",
                )?,
                measurement_schema_version: as_u32(
                    required_i64(&row, 11, "measurement_schema_version")?,
                    "measurement_schema_version",
                )?,
                feature_version: feature_version.clone(),
                source_revision: unsigned(&row, 12, "source_revision")?,
                source_fingerprint: unsigned(&row, 13, "source_fingerprint")?,
                payload_schema: required_string(&row, 14, "payload_schema")?,
                payload_json: required_string(&row, 15, "payload_json")?,
                loss_stage: (!loss_stage.is_empty()).then_some(loss_stage),
                loss_count: unsigned(&row, 17, "loss_count")?,
            })
        })
        .collect()
}

fn read_diagnostic_v1(path: &Path) -> Result<Vec<LegacyDiagnosticRecord>, String> {
    let file = File::open(path).map_err(|error| error.to_string())?;
    let reader = SerializedFileReader::new(file).map_err(|error| error.to_string())?;
    reader
        .get_row_iter(None)
        .map_err(|error| error.to_string())?
        .enumerate()
        .map(|(index, row)| {
            let row = row.map_err(|error| format!("row {}: {error}", index + 1))?;
            Ok(LegacyDiagnosticRecord {
                sequence: unsigned(&row, 0, "sequence")?,
                record_type: required_string(&row, 1, "record_type")?,
                source: required_string(&row, 2, "source")?,
                event_time_us: unsigned(&row, 3, "event_time_us")?,
                receive_time_us: unsigned(&row, 4, "receive_time_us")?,
                measurement_schema_version: as_u32(
                    required_i64(&row, 5, "measurement_schema_version")?,
                    "measurement_schema_version",
                )?,
                source_revision: unsigned(&row, 6, "source_revision")?,
                source_fingerprint: unsigned(&row, 7, "source_fingerprint")?,
                diagnostic_payload: required_string(&row, 8, "payload")?,
            })
        })
        .collect()
}

fn unsigned(row: &parquet::record::Row, index: usize, field: &str) -> Result<u64, String> {
    as_u64(required_i64(row, index, field)?, field)
}
