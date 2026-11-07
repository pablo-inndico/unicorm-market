//! Concrete candidate files for future custodied continuation export.
//! Framing alone never certifies typed state, original Settings, a validated
//! terminal cursor, successful writer return, durability or causal replay.
mod frame;
mod scope;
mod writer;
pub use frame::CandidateFrameKind;
mod reader;
pub use reader::inspect_candidate_framing;

/// Byte-framing evidence only. Not typed-state, origin, cursor, or durability proof.
#[derive(Clone, Debug, PartialEq)]
pub struct CandidateFramingSummary {
    pub settings: v2_runtime_core::SharedSettingsSnapshot,
    pub scope: CandidateScope,
    /// Preceding state/row frames, excluding CandidateEnd.
    pub frame_count: u64,
    pub rpi_rows: u32,
    pub total_bytes: u64,
    pub preceding_sha256: [u8; 32],
}
pub use scope::CandidateScope;
pub use writer::CandidateWriter;

pub(super) const MAX_FRAME: usize = 16_384;
pub(super) const MAX_BYTES: u64 = 16 * 1024 * 1024;
pub(super) const MAX_ROWS: u32 = 262_144;
pub(super) const MAX_PATH: usize = 4096;

#[cfg(test)]
mod failure_spec;
#[cfg(all(test, unix))]
mod process_spec;
#[cfg(test)]
mod spec;
