//! Immutable inputs shared by every table in one report.
use std::{fs::File, io::Read, path::Path};

use serde_json::Value;
use v2_operation_settings::{OperationCandidate, SharedOperationSnapshot};
use v2_runtime_core::SettingsSnapshot;

use super::{SETTINGS, STATUS};

const METADATA_LIMIT: usize = 1_048_576;

pub(super) fn read_text(path: &Path) -> Result<String, String> {
    let file = File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut bytes = Vec::new();
    file.take(METADATA_LIMIT as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| format!("{}: {e}", path.display()))?;
    if bytes.len() > METADATA_LIMIT {
        return Err(format!("{} exceeds metadata limit", path.display()));
    }
    String::from_utf8(bytes).map_err(|e| format!("{}: {e}", path.display()))
}

pub(super) fn json(file: &str, raw: &str) -> Result<Value, String> {
    serde_json::from_str(raw).map_err(|e| format!("{file}: {e}"))
}

pub(super) struct Run {
    pub settings: SharedOperationSnapshot,
    pub scope: String,
    pub until: u64,
}

impl Run {
    pub fn verify(folder: &Path, status: &Value) -> Result<Self, String> {
        let settings = OperationCandidate::parse(&read_text(&folder.join(SETTINGS))?)
            .and_then(|s| s.accept(1))
            .map_err(|e| format!("{SETTINGS}: {e:?}"))?;
        let applied =
            SettingsSnapshot::decode_saved(&read_text(&folder.join("settings.snapshot"))?)
                .map_err(|e| format!("settings.snapshot: {e:?}"))?;
        let meta = json("run.json", &read_text(&folder.join("run.json"))?)?;
        let operation_id = settings.fingerprint().to_string();
        let applied_id = applied.fingerprint().to_string();
        let scope = v2_direction_host::measurement_scope(&applied, &settings);
        for (file, observed, expected) in [
            (
                "operation.settings and run.json",
                &meta["operation_settings_fingerprint"],
                operation_id.as_str(),
            ),
            (
                "settings.snapshot and run.json",
                &meta["general_settings_snapshot_fingerprint"],
                applied_id.as_str(),
            ),
            (
                "operation.settings and status.json",
                &status["settings_fingerprint"],
                operation_id.as_str(),
            ),
            (
                "settings scope and status.json",
                &status["measurement_scope"],
                scope.as_str(),
            ),
        ] {
            if observed.as_str() != Some(expected) {
                return Err(format!("{file}: missing or conflicting identity"));
            }
        }
        let until = status["last_event_exchange_us"]
            .as_u64()
            .filter(|t| *t <= i64::MAX as u64)
            .ok_or_else(|| format!("{STATUS}: invalid or missing exchange cutoff"))?;
        Ok(Self {
            settings,
            scope,
            until,
        })
    }
}
