use crate::{
    SegmentManifest,
    capture_run::manifest_root,
    parquet_write::{write_bytes, write_i64, write_optional_i64},
};
use parquet::{file::writer::SerializedFileWriter, schema::parser::parse_message_type};
use sha2::{Digest, Sha256};
use std::{
    fs,
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
};
use v2_runtime_core::{SettingsCandidate, SettingsPort, SharedSettingsSnapshot};

static NEXT: AtomicU64 = AtomicU64::new(0);
const SCHEMA: &str = r#"message typed_segment_v2 {
 REQUIRED INT64 sequence_first; REQUIRED INT64 sequence; OPTIONAL INT64 previous_sequence;
 REQUIRED INT64 source_generation; REQUIRED BYTE_ARRAY record_type (UTF8);
 REQUIRED BYTE_ARRAY event_family (UTF8); REQUIRED BYTE_ARRAY instrument (UTF8);
 REQUIRED BYTE_ARRAY source (UTF8); REQUIRED INT64 event_time_us; REQUIRED INT64 receive_time_us;
 REQUIRED INT64 schema_version; REQUIRED INT64 measurement_schema_version;
 REQUIRED INT64 source_revision; REQUIRED INT64 source_fingerprint;
 REQUIRED BYTE_ARRAY payload_schema (UTF8); REQUIRED BYTE_ARRAY payload_json (UTF8);
 REQUIRED BYTE_ARRAY loss_stage (UTF8); REQUIRED INT64 loss_count;
}"#;

pub(super) struct LegacyCapture {
    root: PathBuf,
    pub base: PathBuf,
    pub sidecars: PathBuf,
    pub settings: SharedSettingsSnapshot,
    pub manifest: SegmentManifest,
}
impl LegacyCapture {
    pub fn new() -> Self {
        // Schema2's signed column supports only this actual historical identity range.
        let settings = (0..100)
            .find_map(|n| {
                let mut candidate = SettingsCandidate::minimal("BTCUSDT");
                candidate.starting_capital_quote += f64::from(n);
                let settings = SettingsPort::new().apply(candidate).unwrap();
                (settings.fingerprint() <= i64::MAX as u64).then_some(settings)
            })
            .expect("bounded real Settings fixture for the old signed column");
        let root = std::env::temp_dir().join(format!(
            "v2-legacy-base-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let base = root.join("legacy-base");
        fs::create_dir_all(&base).unwrap();
        let parquet = base.join("segment-000001.parquet");
        let mut writer = SerializedFileWriter::new(
            fs::File::create(&parquet).unwrap(),
            Arc::new(parse_message_type(SCHEMA).unwrap()),
            Default::default(),
        )
        .unwrap();
        let mut group = writer.next_row_group().unwrap();
        write_i64(&mut group, vec![6]).unwrap();
        write_i64(&mut group, vec![7]).unwrap();
        write_optional_i64(&mut group, vec![Some(5)]).unwrap();
        write_i64(&mut group, vec![3]).unwrap();
        for value in [
            "normalized_market_event",
            "trade",
            "BTCUSDT",
            "binance-futures-trade",
        ] {
            write_bytes(&mut group, vec![value]).unwrap();
        }
        for value in [
            10,
            11,
            2,
            1,
            i64::try_from(settings.revision()).unwrap(),
            i64::try_from(settings.fingerprint()).unwrap(),
        ] {
            write_i64(&mut group, vec![value]).unwrap();
        }
        for value in [
            "typed-market-payload-v2",
            r#"{"kind":"trade","price":1,"quantity":2}"#,
            "",
        ] {
            write_bytes(&mut group, vec![value]).unwrap();
        }
        write_i64(&mut group, vec![0]).unwrap();
        group.close().unwrap();
        writer.close().unwrap();
        let manifest = SegmentManifest {
            capture_run_id: "legacy-base".into(),
            segment_id: 1,
            parquet_file: "segment-000001.parquet".into(),
            settings_revision: settings.revision(),
            settings_fingerprint: settings.fingerprint(),
            schema_version: 2,
            measurement_schema_version: 1,
            payload_schema: "typed-market-payload-v2".into(),
            feature_versions: vec!["legacy-feature-v2".into()],
            sources: vec!["binance-futures-trade".into()],
            source_generations: vec![3],
            event_time_min_us: 10,
            event_time_max_us: 10,
            receive_time_min_us: 11,
            receive_time_max_us: 11,
            row_count: 1,
            sequence_gaps: 0,
            loss_ranges: vec![],
            checksum_sha256: format!("{:x}", Sha256::digest(fs::read(parquet).unwrap())),
            complete: true,
            incomplete_reason: None,
            source_revision: settings.revision(),
            source_fingerprint: settings.fingerprint(),
        };
        let this = Self {
            sidecars: root.join("observations"),
            root,
            base,
            settings,
            manifest,
        };
        this.save();
        this
    }
    pub fn save(&self) {
        self.save_value(serde_json::to_value(&self.manifest).unwrap());
    }
    pub fn save_without(&self, fields: &[&str]) {
        let mut value = serde_json::to_value(&self.manifest).unwrap();
        for field in fields {
            value.as_object_mut().unwrap().remove(*field);
        }
        self.save_value(value);
    }
    fn save_value(&self, value: serde_json::Value) {
        fs::write(
            self.base.join("segment-000001.manifest.json"),
            serde_json::to_vec(&value).unwrap(),
        )
        .unwrap();
        let (count, digest) = manifest_root(&self.base).unwrap();
        fs::write(
            self.base.join("run.complete.json"),
            serde_json::to_vec(&serde_json::json!({
                "schema_version":1,"capture_run_id":"legacy-base","complete":true,
                "segment_count":count,"manifest_root_sha256":digest,
            }))
            .unwrap(),
        )
        .unwrap();
    }
}
impl Drop for LegacyCapture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}
