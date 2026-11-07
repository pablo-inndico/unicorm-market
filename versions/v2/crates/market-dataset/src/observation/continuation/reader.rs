use super::{
    CandidateFrameKind as Kind, CandidateFramingSummary, CandidateScope, MAX_BYTES, MAX_FRAME,
    frame,
};
use sha2::{Digest, Sha256};
use std::{fs::File, io::Read, path::Path};
use v2_runtime_core::SharedSettingsSnapshot;

/// Inspect byte framing against EXPECTED original scope and full Settings.
/// Never substitutes file-provided identity or the latest Settings. A match is
/// not original-allocation authentication, typed-state validation or replay proof.
pub fn inspect_candidate_framing(
    path: &Path,
    settings: SharedSettingsSnapshot,
    expected: &CandidateScope,
) -> Result<CandidateFramingSummary, String> {
    expected.validate(&settings)?;
    let mut input = File::open(path).map_err(|e| e.to_string())?;
    if input.metadata().map_err(|e| e.to_string())?.len() > MAX_BYTES {
        return Err("candidate exceeds byte budget".into());
    }
    let (prefix, length) = expected.prefix(&settings);
    let mut header = [0u8; 198];
    read(&mut input, &mut header[..70])?;
    if header[..70] != prefix[..70] {
        return Err("candidate expected identity mismatch".into());
    }
    read(&mut input, &mut header[70..length])?;
    if header[..length] != prefix[..length] {
        return Err("candidate expected capture mismatch".into());
    }
    let mut hash = Sha256::new();
    hash.update(&header[..length]);
    let mut buffer = [0u8; MAX_FRAME];
    let mut sequence = 1u64;
    let mut bytes = length as u64;
    let mut rows = 0u32;
    let mut next_state = 1u16;
    loop {
        read(&mut input, &mut buffer[..4])?;
        let following = u32::from_le_bytes(buffer[..4].try_into().unwrap()) as usize;
        let total = following
            .checked_add(4)
            .filter(|n| (frame::OVERHEAD..=MAX_FRAME).contains(n))
            .ok_or("candidate frame length exceeds bounds")?;
        let next_bytes = bytes
            .checked_add(total as u64)
            .filter(|n| *n <= MAX_BYTES)
            .ok_or("candidate exceeds byte budget")?;
        read(&mut input, &mut buffer[4..total])?;
        let (kind, payload) = frame::verify(&buffer[..total], sequence)?;
        match kind {
            Kind::CandidateEnd => {
                if next_state != 5
                    || rows != expected.expected_rpi_rows
                    || payload.len() != 52
                    || u64::from_le_bytes(payload[..8].try_into().unwrap()) != sequence - 1
                    || u32::from_le_bytes(payload[8..12].try_into().unwrap()) != rows
                    || u64::from_le_bytes(payload[12..20].try_into().unwrap()) != bytes
                    || payload[20..52] != hash.clone().finalize()[..]
                {
                    return Err("candidate end or stream digest mismatch".into());
                }
                let mut extra = [0];
                if input.read(&mut extra).map_err(|e| e.to_string())? != 0 {
                    return Err("candidate trailing bytes".into());
                }
                return Ok(CandidateFramingSummary {
                    settings,
                    scope: expected.clone(),
                    frame_count: sequence - 1,
                    rpi_rows: rows,
                    total_bytes: next_bytes,
                    preceding_sha256: hash.finalize().into(),
                });
            }
            Kind::ExecutedRpiRows => {
                if next_state != 5 {
                    return Err("candidate rows before complete state frames".into());
                }
                rows = rows
                    .checked_add(frame::row_count(payload)?)
                    .filter(|n| *n <= expected.expected_rpi_rows)
                    .ok_or("candidate row count exceeds expectation")?;
            }
            _ => {
                if next_state > 4 || kind as u16 != next_state || payload.is_empty() {
                    return Err("candidate state frame order or length".into());
                }
                next_state += 1;
            }
        }
        if next_bytes
            .checked_add(frame::END_BYTES)
            .is_none_or(|n| n > MAX_BYTES)
        {
            return Err("candidate has no end-frame byte reserve".into());
        }
        hash.update(&buffer[..total]);
        bytes = next_bytes;
        sequence = sequence
            .checked_add(1)
            .ok_or("candidate frame sequence overflow")?;
    }
}

fn read(input: &mut File, bytes: &mut [u8]) -> Result<(), String> {
    input.read_exact(bytes).map_err(|e| e.to_string())
}
