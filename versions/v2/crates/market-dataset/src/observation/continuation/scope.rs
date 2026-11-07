use super::{MAX_PATH, MAX_ROWS};
use crate::BaseCaptureRunId;
use std::path::{Path, PathBuf};
use v2_market_observation::continuation::ProcessingFence;
use v2_runtime_core::SharedSettingsSnapshot;

/// Expected original identity supplied by the caller; not fence/origin authority.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CandidateScope {
    pub capture: BaseCaptureRunId,
    pub fence: ProcessingFence,
    pub admitted_at_us: u64,
    pub expected_rpi_rows: u32,
}
impl CandidateScope {
    pub(super) fn validate(&self, settings: &SharedSettingsSnapshot) -> Result<(), String> {
        let p = &settings.candidate().observation_policy;
        let capacity = p.high_rate_queue_capacity.checked_mul(32);
        if self.expected_rpi_rows > MAX_ROWS
            || (p.executed_trade_bridge
                && !capacity.is_some_and(|n| {
                    n <= MAX_ROWS as usize && self.expected_rpi_rows as usize <= n
                }))
            || (!p.executed_trade_bridge && self.expected_rpi_rows != 0)
        {
            return Err("unsupported candidate row profile".into());
        }
        Ok(())
    }

    pub(super) fn namespace(&self, settings: &SharedSettingsSnapshot) -> String {
        let i = self.fence.instance();
        // Maximum239 ASCII bytes: no ambiguous delimiter parsing or user path.
        format!(
            "c{}-{}-s{}-r{}-h{:016x}-n{:016x}-e{:016x}-f{:016x}",
            self.capture.as_str().len(),
            self.capture,
            settings.schema_version(),
            settings.revision(),
            settings.fingerprint(),
            i.process_nonce(),
            i.owner_epoch(),
            self.fence.ordinal()
        )
    }

    pub(super) fn prefix(&self, settings: &SharedSettingsSnapshot) -> ([u8; 198], usize) {
        let mut out = [0; 198];
        out[..8].copy_from_slice(b"V2CONT01");
        out[8..12].copy_from_slice(&1u32.to_le_bytes());
        out[12..16].copy_from_slice(&settings.schema_version().to_le_bytes());
        let i = self.fence.instance();
        for (slot, value) in out[16..64].chunks_exact_mut(8).zip([
            i.process_nonce(),
            i.owner_epoch(),
            self.fence.ordinal(),
            self.admitted_at_us,
            settings.revision(),
            settings.fingerprint(),
        ]) {
            slot.copy_from_slice(&value.to_le_bytes());
        }
        out[64..68].copy_from_slice(&self.expected_rpi_rows.to_le_bytes());
        let id = self.capture.as_str().as_bytes();
        out[68..70].copy_from_slice(&(id.len() as u16).to_le_bytes());
        out[70..70 + id.len()].copy_from_slice(id);
        (out, 70 + id.len())
    }
}

pub(super) fn anchor(path: &Path) -> Result<PathBuf, String> {
    if path.as_os_str().as_encoded_bytes().len() > MAX_PATH {
        return Err("candidate anchor exceeds path budget".into());
    }
    let resolved = path.canonicalize().map_err(|e| e.to_string())?;
    if !resolved.is_dir() || resolved.as_os_str().as_encoded_bytes().len() > MAX_PATH {
        return Err("candidate anchor is not a bounded existing directory".into());
    }
    Ok(resolved)
}
