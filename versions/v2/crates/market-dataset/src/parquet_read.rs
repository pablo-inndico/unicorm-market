use std::{fs::File, path::Path};

use parquet::{
    file::{reader::FileReader, serialized_reader::SerializedFileReader},
    record::RowAccessor,
};

use crate::DatasetRecord;

pub(crate) fn read_current_rows(path: &Path) -> Result<Vec<DatasetRecord>, String> {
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
                Some(as_u64(
                    row.get_long(2).map_err(|error| error.to_string())?,
                    "previous_sequence",
                )?)
            };
            let loss_stage = required_string(&row, 17, "loss_stage")?;
            Ok(DatasetRecord {
                sequence_first: as_u64(required_i64(&row, 0, "sequence_first")?, "sequence_first")?,
                sequence: as_u64(required_i64(&row, 1, "sequence")?, "sequence")?,
                previous_sequence,
                source_generation: as_u64(
                    required_i64(&row, 3, "source_generation")?,
                    "source_generation",
                )?,
                record_type: required_string(&row, 4, "record_type")?,
                event_family: required_string(&row, 5, "event_family")?,
                instrument: required_string(&row, 6, "instrument")?,
                source: required_string(&row, 7, "source")?,
                event_time_us: as_u64(required_i64(&row, 8, "event_time_us")?, "event_time_us")?,
                receive_time_us: as_u64(
                    required_i64(&row, 9, "receive_time_us")?,
                    "receive_time_us",
                )?,
                schema_version: as_u32(
                    required_i64(&row, 10, "schema_version")?,
                    "schema_version",
                )?,
                measurement_schema_version: as_u32(
                    required_i64(&row, 11, "measurement_schema_version")?,
                    "measurement_schema_version",
                )?,
                feature_version: required_string(&row, 12, "feature_version")?,
                source_revision: as_u64(
                    required_i64(&row, 13, "source_revision")?,
                    "source_revision",
                )?,
                source_fingerprint: required_string(&row, 14, "source_fingerprint")?
                    .parse()
                    .map_err(|_| "source_fingerprint is not a u64".to_owned())?,
                payload_schema: required_string(&row, 15, "payload_schema")?,
                payload_json: required_string(&row, 16, "payload_json")?,
                loss_stage: (!loss_stage.is_empty()).then_some(loss_stage),
                loss_count: as_u64(required_i64(&row, 18, "loss_count")?, "loss_count")?,
            })
        })
        .collect()
}

pub(crate) fn required_i64(
    row: &parquet::record::Row,
    index: usize,
    field: &str,
) -> Result<i64, String> {
    row.get_long(index)
        .map_err(|error| format!("{field}: {error}"))
}

pub(crate) fn required_string(
    row: &parquet::record::Row,
    index: usize,
    field: &str,
) -> Result<String, String> {
    row.get_string(index)
        .cloned()
        .map_err(|error| format!("{field}: {error}"))
}

pub(crate) fn as_u64(value: i64, field: &str) -> Result<u64, String> {
    u64::try_from(value).map_err(|_| format!("{field} is negative"))
}

pub(crate) fn as_u32(value: i64, field: &str) -> Result<u32, String> {
    u32::try_from(value).map_err(|_| format!("{field} is outside u32"))
}
