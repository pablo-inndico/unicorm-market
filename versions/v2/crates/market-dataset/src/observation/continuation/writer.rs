use super::{
    CandidateFrameKind as Kind, CandidateFramingSummary, CandidateScope, MAX_BYTES, MAX_FRAME,
    frame, scope,
};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File, OpenOptions},
    io::Write,
    path::{Path, PathBuf},
};
use v2_market_observation::RpiContinuationRow;
use v2_runtime_core::SharedSettingsSnapshot;
#[cfg(all(unix, feature = "continuation-file-test-support"))]
mod test_support;

/// Synchronous File owner. Only a custodied storage actor may call this API.
/// Output grants no semantic, origin, terminal-cursor, durability or replay proof.
pub struct CandidateWriter {
    data: File,
    path: PathBuf,
    settings: SharedSettingsSnapshot,
    scope: CandidateScope,
    buffer: [u8; MAX_FRAME],
    hash: Sha256,
    bytes: u64,
    sequence: u64,
    rows: u32,
    next_state: u16,
    broken: bool,
    ended: bool,
    #[cfg(test)]
    panic_after_write: bool,
    #[cfg(all(unix, feature = "continuation-file-test-support"))]
    after_write_payload: Option<Box<dyn std::any::Any + Send>>,
}
impl CandidateWriter {
    /// Maximum complete state payload in one version1 frame, excluding envelope.
    pub const MAX_STATE_PAYLOAD_BYTES: usize = frame::MAX_PAYLOAD;
    /// Maximum typed rows per append; the final frame may contain fewer rows.
    pub const MAX_ROWS_PER_FRAME: usize = frame::MAX_ROW_FRAME;
    /// Creates a fresh original-scope namespace beneath an existing anchor.
    /// Failed candidates remain; collisions are never reopened or overwritten.
    pub fn open(
        anchor: &Path,
        settings: SharedSettingsSnapshot,
        scope: CandidateScope,
    ) -> Result<Self, String> {
        scope.validate(&settings)?;
        let root = scope::anchor(anchor)?.join(scope.namespace(&settings));
        fs::create_dir(&root).map_err(|e| e.to_string())?;
        let path = root.join("state.candidate");
        let mut data = OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(&path)
            .map_err(|e| e.to_string())?;
        let (prefix, length) = scope.prefix(&settings);
        data.write_all(&prefix[..length])
            .map_err(|e| e.to_string())?;
        let mut hash = Sha256::new();
        hash.update(&prefix[..length]);
        Ok(Self {
            data,
            path,
            settings,
            scope,
            buffer: [0; MAX_FRAME],
            hash,
            bytes: length as u64,
            sequence: 1,
            rows: 0,
            next_state: 1,
            broken: false,
            ended: false,
            #[cfg(test)]
            panic_after_write: false,
            #[cfg(all(unix, feature = "continuation-file-test-support"))]
            after_write_payload: None,
        })
    }
    /// Exact candidate location; file existence is never recovery readiness.
    pub fn path(&self) -> &Path {
        &self.path
    }
    /// The original complete supplied snapshot, without a configuration projection.
    pub fn settings(&self) -> &SharedSettingsSnapshot {
        &self.settings
    }
    /// Actual candidate identity data; does not authenticate a producer binding.
    pub fn scope(&self) -> &CandidateScope {
        &self.scope
    }
    /// Refuse further writes after caller validation/encoding failure. No I/O,
    /// rewind, deletion or revocation of already-written framing is performed.
    pub fn invalidate(&mut self) {
        self.broken = true;
    }

    fn enter(&mut self) -> Result<(), String> {
        if self.broken || self.ended {
            return Err("candidate writer failed or ended".into());
        }
        self.broken = true;
        Ok(())
    }

    /// Append the next COMPLETE bounded state payload, schema1. Framing only;
    /// the caller owns the typed codec and complete-role validation.
    pub fn append_state(&mut self, kind: Kind, payload: &[u8]) -> Result<(), String> {
        self.enter()?;
        if self.next_state > 4
            || kind as u16 != self.next_state
            || payload.is_empty()
            || payload.len() > frame::MAX_PAYLOAD
        {
            return Err("invalid candidate state order or size".into());
        }
        let budget = self.budget(kind, payload.len())?;
        self.buffer[frame::PAYLOAD_START..frame::PAYLOAD_START + payload.len()]
            .copy_from_slice(payload);
        self.write_prepared(kind, payload.len(), budget)?;
        self.next_state += 1;
        self.broken = false;
        Ok(())
    }

    /// One original-range row batch, preserving all raw scalar bits and order.
    /// No market-domain validation, accumulation or unit conversion is performed.
    pub fn append_rows(&mut self, rows: &[RpiContinuationRow]) -> Result<(), String> {
        self.enter()?;
        if self.next_state != 5 || rows.is_empty() || rows.len() > frame::MAX_ROW_FRAME {
            return Err("invalid candidate row order or batch size".into());
        }
        let next = self
            .rows
            .checked_add(rows.len() as u32)
            .filter(|n| *n <= self.scope.expected_rpi_rows)
            .ok_or("candidate row count exceeds expectation")?;
        let length = rows.len() * 32;
        let budget = self.budget(Kind::ExecutedRpiRows, length)?;
        frame::rows_into(
            &mut self.buffer[frame::PAYLOAD_START..frame::PAYLOAD_START + length],
            rows,
        );
        self.write_prepared(Kind::ExecutedRpiRows, length, budget)?;
        self.rows = next;
        self.broken = false;
        Ok(())
    }

    /// Writes a framing end only. Future child MUST validate its original cursor
    /// through terminal completion first. This method cannot certify that fact,
    /// successful writer teardown, synchronization, origin or replay eligibility.
    pub fn finish_candidate(&mut self) -> Result<CandidateFramingSummary, String> {
        self.enter()?;
        if self.next_state != 5 || self.rows != self.scope.expected_rpi_rows {
            return Err("candidate state or row stream is incomplete".into());
        }
        let budget = self.budget(Kind::CandidateEnd, 52)?;
        let count = self.sequence - 1;
        let digest: [u8; 32] = self.hash.clone().finalize().into();
        let payload = &mut self.buffer[frame::PAYLOAD_START..frame::PAYLOAD_START + 52];
        payload[..8].copy_from_slice(&count.to_le_bytes());
        payload[8..12].copy_from_slice(&self.rows.to_le_bytes());
        payload[12..20].copy_from_slice(&self.bytes.to_le_bytes());
        payload[20..52].copy_from_slice(&digest);
        self.write_prepared(Kind::CandidateEnd, 52, budget)?;
        self.ended = true;
        Ok(CandidateFramingSummary {
            settings: self.settings.clone(),
            scope: self.scope.clone(),
            frame_count: count,
            rpi_rows: self.rows,
            total_bytes: self.bytes,
            preceding_sha256: digest,
        })
    }

    fn budget(&self, kind: Kind, length: usize) -> Result<(u64, u64), String> {
        if length > frame::MAX_PAYLOAD {
            return Err("candidate payload exceeds frame budget".into());
        }
        let total = frame::OVERHEAD + length;
        let bytes = self
            .bytes
            .checked_add(total as u64)
            .ok_or("candidate byte overflow")?;
        let reserve = if kind == Kind::CandidateEnd {
            0
        } else {
            frame::END_BYTES
        };
        if bytes.checked_add(reserve).is_none_or(|n| n > MAX_BYTES) {
            return Err("candidate exceeds byte budget".into());
        }
        let sequence = self
            .sequence
            .checked_add(1)
            .ok_or("candidate sequence overflow")?;
        Ok((bytes, sequence))
    }

    fn write_prepared(
        &mut self,
        kind: Kind,
        length: usize,
        (bytes, sequence): (u64, u64),
    ) -> Result<(), String> {
        let total = frame::seal(&mut self.buffer, self.sequence, kind, length)?;
        // enter() latched failure BEFORE any preparation or I/O. Nothing clears
        // it on error/unwind, including write_all returning after a partial write.
        self.data
            .write_all(&self.buffer[..total])
            .map_err(|e| e.to_string())?;
        #[cfg(all(unix, feature = "continuation-file-test-support"))]
        if let Some(payload) = self.after_write_payload.take() {
            std::panic::resume_unwind(payload);
        }
        #[cfg(test)]
        if std::mem::take(&mut self.panic_after_write) {
            panic!("candidate fixture interruption after actual write");
        }
        if kind != Kind::CandidateEnd {
            self.hash.update(&self.buffer[..total]);
        }
        self.bytes = bytes;
        self.sequence = sequence;
        Ok(())
    }

    #[cfg(test)]
    pub(super) fn replace_file_for_test(&mut self, file: File) -> File {
        std::mem::replace(&mut self.data, file)
    }
    #[cfg(test)]
    pub(super) fn interrupt_after_write_for_test(&mut self) {
        self.panic_after_write = true;
    }
    #[cfg(test)]
    pub(super) fn set_bytes_for_test(&mut self, bytes: u64) {
        self.bytes = bytes;
    }
    #[cfg(test)]
    pub(super) fn first_payload_byte_for_test(&self) -> u8 {
        self.buffer[frame::PAYLOAD_START]
    }
}
