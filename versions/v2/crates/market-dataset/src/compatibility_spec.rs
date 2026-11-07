use std::{fs, path::Path, sync::Arc};

use parquet::{file::writer::SerializedFileWriter, schema::parser::parse_message_type};

use crate::{
    CompatibleDatasetSegment,
    parquet_write::{write_bytes, write_i64, write_optional_i64},
    read_compatible_segment,
};

const V1_SCHEMA: &str = r#"
message legacy_debug_segment {
  REQUIRED INT64 sequence;
  REQUIRED BYTE_ARRAY record_type (UTF8);
  REQUIRED BYTE_ARRAY source (UTF8);
  REQUIRED INT64 event_time_us;
  REQUIRED INT64 receive_time_us;
  REQUIRED INT64 measurement_schema_version;
  REQUIRED INT64 source_revision;
  REQUIRED INT64 source_fingerprint;
  REQUIRED BYTE_ARRAY payload (UTF8);
}
"#;

const V2_SCHEMA: &str = r#"
message typed_segment_v2 {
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
  REQUIRED INT64 source_revision;
  REQUIRED INT64 source_fingerprint;
  REQUIRED BYTE_ARRAY payload_schema (UTF8);
  REQUIRED BYTE_ARRAY payload_json (UTF8);
  REQUIRED BYTE_ARRAY loss_stage (UTF8);
  REQUIRED INT64 loss_count;
}
"#;

#[test]
fn schema_one_is_readable_only_as_non_authoritative_diagnostic_data() {
    let path = fixture_path("legacy-v1");
    write_v1(&path);
    let decoded = read_compatible_segment(&path, 1, &[]).unwrap();
    let CompatibleDatasetSegment::LegacyDiagnosticV1(rows) = decoded else {
        panic!("schema one must remain diagnostic-only");
    };
    assert_eq!(rows[0].sequence, 7);
    assert_eq!(rows[0].diagnostic_payload, "DepthSnapshot { debug: true }");
    let _ = fs::remove_file(path);
}

#[test]
fn schema_two_recovers_the_single_manifest_feature_identity() {
    let path = fixture_path("legacy-v2");
    write_v2(&path);
    let features = vec!["legacy-feature-v2".to_owned()];
    let decoded = read_compatible_segment(&path, 2, &features).unwrap();
    let CompatibleDatasetSegment::LegacyTypedV2(rows) = decoded else {
        panic!("schema two must use its explicit compatibility reader");
    };
    assert_eq!(rows[0].feature_version, "legacy-feature-v2");
    assert_eq!(rows[0].source_generation, 3);
    assert!(read_compatible_segment(&path, 2, &[]).is_err());
    let _ = fs::remove_file(path);
}

fn write_v1(path: &Path) {
    let mut writer = writer(path, V1_SCHEMA);
    let mut group = writer.next_row_group().unwrap();
    write_i64(&mut group, vec![7]).unwrap();
    write_bytes(&mut group, vec!["normalized_market_event"]).unwrap();
    write_bytes(&mut group, vec!["binance-futures-depth"]).unwrap();
    write_i64(&mut group, vec![10]).unwrap();
    write_i64(&mut group, vec![11]).unwrap();
    write_i64(&mut group, vec![1]).unwrap();
    write_i64(&mut group, vec![2]).unwrap();
    write_i64(&mut group, vec![3]).unwrap();
    write_bytes(&mut group, vec!["DepthSnapshot { debug: true }"]).unwrap();
    group.close().unwrap();
    writer.close().unwrap();
}

fn write_v2(path: &Path) {
    let mut writer = writer(path, V2_SCHEMA);
    let mut group = writer.next_row_group().unwrap();
    write_i64(&mut group, vec![6]).unwrap();
    write_i64(&mut group, vec![7]).unwrap();
    write_optional_i64(&mut group, vec![Some(5)]).unwrap();
    write_i64(&mut group, vec![3]).unwrap();
    write_bytes(&mut group, vec!["normalized_market_event"]).unwrap();
    write_bytes(&mut group, vec!["trade"]).unwrap();
    write_bytes(&mut group, vec!["BTCUSDT"]).unwrap();
    write_bytes(&mut group, vec!["binance-futures-trade"]).unwrap();
    write_i64(&mut group, vec![10]).unwrap();
    write_i64(&mut group, vec![11]).unwrap();
    write_i64(&mut group, vec![2]).unwrap();
    write_i64(&mut group, vec![1]).unwrap();
    write_i64(&mut group, vec![2]).unwrap();
    write_i64(&mut group, vec![3]).unwrap();
    write_bytes(&mut group, vec!["typed-market-payload-v2"]).unwrap();
    write_bytes(
        &mut group,
        vec![r#"{"kind":"trade","price":1,"quantity":2}"#],
    )
    .unwrap();
    write_bytes(&mut group, vec![""]).unwrap();
    write_i64(&mut group, vec![0]).unwrap();
    group.close().unwrap();
    writer.close().unwrap();
}

fn writer(path: &Path, schema: &str) -> SerializedFileWriter<fs::File> {
    let _ = fs::remove_file(path);
    let file = fs::File::create(path).unwrap();
    SerializedFileWriter::new(
        file,
        Arc::new(parse_message_type(schema).unwrap()),
        Default::default(),
    )
    .unwrap()
}

fn fixture_path(name: &str) -> std::path::PathBuf {
    std::env::temp_dir().join(format!("v2-dataset-{name}-{}.parquet", std::process::id()))
}
