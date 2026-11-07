use std::{fs, path::Path, sync::Arc, time::Instant};

#[cfg(test)]
use std::sync::{LazyLock, Mutex};

use parquet::{file::writer::SerializedFileWriter, schema::parser::parse_message_type};
use sha2::{Digest, Sha256};

use crate::{
    DatasetRecord, SegmentManifest,
    continuity::SequenceCursor,
    parquet_write::{write_bytes, write_i64, write_optional_i64},
    segment_manifest::{ManifestInput, build_manifest},
};

const SCHEMA: &str = r#"
message market_evidence_segment {
  REQUIRED INT64 sequence_first;
  REQUIRED INT64 sequence;
  OPTIONAL INT64 previous_sequence;
  REQUIRED INT64 source_generation;
  REQUIRED BYTE_ARRAY record_type (UTF8);
  REQUIRED BYTE_ARRAY event_family (UTF8);
  REQUIRED BYTE_ARRAY instrument (UTF8);
  REQUIRED BYTE_ARRAY source (UTF8);
  REQUIRED INT64 event_time_us;
  REQUIRED INT64 receive_time_us;
  REQUIRED INT64 schema_version;
  REQUIRED INT64 measurement_schema_version;
  REQUIRED BYTE_ARRAY feature_version (UTF8);
  REQUIRED INT64 source_revision;
  REQUIRED BYTE_ARRAY source_fingerprint (UTF8);
  REQUIRED BYTE_ARRAY payload_schema (UTF8);
  REQUIRED BYTE_ARRAY payload_json (UTF8);
  REQUIRED BYTE_ARRAY loss_stage (UTF8);
  REQUIRED INT64 loss_count;
}
"#;

pub(crate) struct SegmentWriteResult {
    pub(crate) manifest: SegmentManifest,
    pub(crate) parquet_write_us: u64,
    pub(crate) manifest_write_us: u64,
    pub(crate) parquet_bytes: u64,
}

pub(crate) struct SegmentWriteRequest<'a> {
    pub(crate) root: &'a Path,
    pub(crate) capture_run_id: &'a str,
    pub(crate) id: u64,
    pub(crate) settings_identity: (u64, u64),
    pub(crate) rows: &'a [DatasetRecord],
    pub(crate) incomplete: Option<String>,
}

#[cfg(test)]
static FAIL_FINAL_DIRECTORY_SYNC: LazyLock<Mutex<Option<std::path::PathBuf>>> =
    LazyLock::new(|| Mutex::new(None));

#[cfg(test)]
pub(crate) fn fail_next_final_directory_sync(root: &Path) {
    if let Ok(mut target) = FAIL_FINAL_DIRECTORY_SYNC.lock() {
        *target = Some(root.to_path_buf());
    }
}

pub(crate) fn write_segment(
    request: SegmentWriteRequest<'_>,
    continuity: &mut SequenceCursor,
) -> Result<SegmentWriteResult, String> {
    let mut next_continuity = continuity.clone();
    let SegmentWriteRequest {
        root,
        capture_run_id,
        id,
        settings_identity,
        rows,
        incomplete,
    } = request;
    fs::create_dir_all(root).map_err(|error| error.to_string())?;
    let partial = root.join(format!("segment-{id:020}.parquet.partial"));
    let parquet_path = root.join(format!("segment-{id:020}.parquet"));
    let manifest_path = root.join(format!("segment-{id:020}.manifest.json"));
    if parquet_path.exists() || manifest_path.exists() {
        return Err("exclusive segment or manifest path already exists".to_owned());
    }
    let parquet_started = Instant::now();
    let schema = Arc::new(parse_message_type(SCHEMA).map_err(|error| error.to_string())?);
    let file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&partial)
        .map_err(|error| error.to_string())?;
    let mut writer = SerializedFileWriter::new(file, schema, Default::default())
        .map_err(|error| error.to_string())?;
    let mut group = writer.next_row_group().map_err(|error| error.to_string())?;
    write_i64(
        &mut group,
        rows.iter().map(|row| row.sequence_first as i64).collect(),
    )?;
    write_i64(
        &mut group,
        rows.iter().map(|row| row.sequence as i64).collect(),
    )?;
    write_optional_i64(
        &mut group,
        rows.iter().map(|row| row.previous_sequence).collect(),
    )?;
    write_i64(
        &mut group,
        rows.iter()
            .map(|row| row.source_generation as i64)
            .collect(),
    )?;
    write_bytes(
        &mut group,
        rows.iter().map(|row| row.record_type.as_str()).collect(),
    )?;
    write_bytes(
        &mut group,
        rows.iter().map(|row| row.event_family.as_str()).collect(),
    )?;
    write_bytes(
        &mut group,
        rows.iter().map(|row| row.instrument.as_str()).collect(),
    )?;
    write_bytes(
        &mut group,
        rows.iter().map(|row| row.source.as_str()).collect(),
    )?;
    write_i64(
        &mut group,
        rows.iter().map(|row| row.event_time_us as i64).collect(),
    )?;
    write_i64(
        &mut group,
        rows.iter().map(|row| row.receive_time_us as i64).collect(),
    )?;
    write_i64(
        &mut group,
        rows.iter()
            .map(|row| i64::from(row.schema_version))
            .collect(),
    )?;
    write_i64(
        &mut group,
        rows.iter()
            .map(|row| i64::from(row.measurement_schema_version))
            .collect(),
    )?;
    write_bytes(
        &mut group,
        rows.iter()
            .map(|row| row.feature_version.as_str())
            .collect(),
    )?;
    write_i64(
        &mut group,
        rows.iter().map(|row| row.source_revision as i64).collect(),
    )?;
    let source_fingerprints = rows
        .iter()
        .map(|row| row.source_fingerprint.to_string())
        .collect::<Vec<_>>();
    write_bytes(
        &mut group,
        source_fingerprints.iter().map(String::as_str).collect(),
    )?;
    write_bytes(
        &mut group,
        rows.iter().map(|row| row.payload_schema.as_str()).collect(),
    )?;
    write_bytes(
        &mut group,
        rows.iter().map(|row| row.payload_json.as_str()).collect(),
    )?;
    write_bytes(
        &mut group,
        rows.iter()
            .map(|row| row.loss_stage.as_deref().unwrap_or(""))
            .collect(),
    )?;
    write_i64(
        &mut group,
        rows.iter().map(|row| row.loss_count as i64).collect(),
    )?;
    group.close().map_err(|error| error.to_string())?;
    writer.close().map_err(|error| error.to_string())?;
    fs::OpenOptions::new()
        .read(true)
        .open(&partial)
        .and_then(|file| file.sync_all())
        .map_err(|error| error.to_string())?;
    fs::rename(&partial, &parquet_path).map_err(|error| error.to_string())?;
    let bytes = fs::read(&parquet_path).map_err(|error| error.to_string())?;
    let checksum = format!("{:x}", Sha256::digest(bytes));
    let manifest = build_manifest(
        ManifestInput {
            capture_run_id,
            id,
            rows,
            file: parquet_path
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .as_ref(),
            checksum,
            incomplete,
            settings_identity,
        },
        &mut next_continuity,
    );
    let parquet_write_us = parquet_started.elapsed().as_micros() as u64;
    let parquet_bytes = fs::metadata(&parquet_path)
        .map_err(|error| error.to_string())?
        .len();
    let manifest_started = Instant::now();
    let manifest_partial = manifest_path.with_extension("json.partial");
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&manifest_partial)
        .map_err(|error| error.to_string())?;
    serde_json::to_writer_pretty(&mut file, &manifest).map_err(|error| error.to_string())?;
    file.sync_all().map_err(|error| error.to_string())?;
    fs::rename(&manifest_partial, &manifest_path).map_err(|error| error.to_string())?;
    if let Err(error) = sync_publication_directory(root) {
        quarantine_uncommitted_publication(&parquet_path, &manifest_path);
        return Err(error);
    }
    *continuity = next_continuity;
    Ok(SegmentWriteResult {
        manifest,
        parquet_write_us,
        manifest_write_us: manifest_started.elapsed().as_micros() as u64,
        parquet_bytes,
    })
}

fn sync_publication_directory(root: &Path) -> Result<(), String> {
    #[cfg(test)]
    if let Ok(mut target) = FAIL_FINAL_DIRECTORY_SYNC.lock()
        && target.as_deref() == Some(root)
    {
        *target = None;
        return Err("injected final directory sync failure".to_owned());
    }
    fs::File::open(root)
        .and_then(|directory| directory.sync_all())
        .map_err(|error| error.to_string())
}

fn quarantine_uncommitted_publication(parquet: &Path, manifest: &Path) {
    let suffix = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |duration| duration.as_nanos());
    for path in [parquet, manifest] {
        if path.is_file() {
            let failed = path.with_extension(format!("failed-{suffix:032x}"));
            let _ = fs::rename(path, failed);
        }
    }
}
