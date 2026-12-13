//! Saved settings, status and bounded stores for an isolated CLI run.
use serde_json::json;
use std::{
    fs,
    path::PathBuf,
    process::Command,
    sync::atomic::{AtomicU64, Ordering},
};
use v2_direction_host::{LiveRow, LogRecord};
use v2_direction_store::{LogSink, SqliteDirectionLog};
use v2_execution_store::{FlowSink, SqliteFlowLog};
use v2_runtime_core::{FileSettingsRepository, SettingsCandidate, SettingsPort};

pub const STATUS: &str = "status.json";
pub const SETTINGS: &str = "operation.settings";
pub const DIRECTION_LOG: &str = "direction.sqlite";
pub const CHAIN_LOG: &str = "entry-flow.sqlite";

pub const OP: &str = "direction.mode = measure\nexecution.mode = shadow\nretention.report_rows = 32\nexecution.maker_fee_bps = 1.25\nexecution.taker_fee_bps = 6.75";
pub const STEP: u64 = 60_000_000;
pub const CUTOFF: u64 = 40 * STEP;
static NEXT: AtomicU64 = AtomicU64::new(0);

pub struct Run {
    pub folder: PathBuf,
    pub key: String,
    pub fp: u64,
}

impl Drop for Run {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.folder).unwrap();
    }
}

impl Run {
    pub fn new() -> Self {
        let folder = std::env::temp_dir().join(format!(
            "report-qa-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&folder).unwrap();
        fs::write(folder.join(SETTINGS), OP).unwrap();
        let settings = v2_operation_settings::OperationCandidate::parse(OP)
            .unwrap()
            .accept(1)
            .unwrap();
        let applied = SettingsPort::new()
            .apply_persisted(
                SettingsCandidate::minimal("BTCUSDT"),
                &FileSettingsRepository::new(folder.join("settings.snapshot")),
            )
            .unwrap();
        let key = v2_direction_host::measurement_scope(&applied, &settings);
        let fp = settings.fingerprint();
        let manifest = json!({
            "operation_settings_fingerprint": fp.to_string(),
            "general_settings_snapshot_fingerprint": applied.fingerprint().to_string()
        });
        fs::write(folder.join("run.json"), manifest.to_string()).unwrap();
        let status = json!({
            "format": "unicorm-flow-status/1",
            "settings_fingerprint": fp.to_string(),
            "measurement_scope": key,
            "last_event_exchange_us": CUTOFF,
            "direction_records": { "written": 45 },
            "chain": { "records": { "written": 0 } }
        });
        fs::write(folder.join(STATUS), status.to_string()).unwrap();
        let run = Self { folder, key, fp };
        let mut dir =
            SqliteDirectionLog::open_bounded(&run.folder.join(DIRECTION_LOG), &settings).unwrap();
        for n in 1..=45 {
            dir.append_scoped(&run.record(n * STEP), Some(&run.key))
                .unwrap();
        }
        let mut chain =
            SqliteFlowLog::open_bounded(&run.folder.join(CHAIN_LOG), &settings).unwrap();
        chain.claim_scope(&run.key).unwrap();
        run
    }

    pub fn record(&self, instant_us: u64) -> LogRecord {
        LogRecord {
            instant_us,
            settings_fingerprint: self.fp,
            reference_price: Some(100.0 + instant_us as f64 / 1e9),
            side: Some(v2_entry_signals::Direction::Up),
            strength: Some(0.8),
            reason: String::new(),
            ceiling: None,
            floor: None,
            live: LiveRow::default(),
            pieces: vec![],
            skipped: vec![],
            pressure: None,
        }
    }

    pub fn text(&self) -> String {
        let result = Command::new(env!("CARGO_BIN_EXE_v2-flow-report"))
            .arg(&self.folder)
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        String::from_utf8(result.stdout).unwrap()
    }

    pub fn assert_unavailable(&self, reason: &str) {
        let text = self.text();
        assert!(
            text.contains("statistics unavailable") && text.contains(reason),
            "{text}"
        );
        assert!(
            !text.contains("mean_bps=")
                && !text.contains("closed simulated trades")
                && !text.contains("no rows yet"),
            "{text}"
        );
    }
}
