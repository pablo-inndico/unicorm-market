/// Candidate wire kinds, distinct from domain owner-role codes.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u16)]
pub enum CandidateFrameKind {
    OpenInterestState = 1,
    ReferenceState = 2,
    FamilyAdmissionState = 3,
    ExecutedRpiState = 4,
    ExecutedRpiRows = 5,
    CandidateEnd = 6,
}

use super::MAX_FRAME;
use sha2::{Digest, Sha256};
use v2_market_observation::RpiContinuationRow;

pub(super) const OVERHEAD: usize = 54;
pub(super) const PAYLOAD_START: usize = 22;
pub(super) const MAX_PAYLOAD: usize = MAX_FRAME - OVERHEAD;
pub(super) const MAX_ROW_FRAME: usize = MAX_PAYLOAD / 32;
pub(super) const END_BYTES: u64 = 106;

impl CandidateFrameKind {
    pub(super) fn decode(code: u16) -> Result<Self, String> {
        match code {
            1 => Ok(Self::OpenInterestState),
            2 => Ok(Self::ReferenceState),
            3 => Ok(Self::FamilyAdmissionState),
            4 => Ok(Self::ExecutedRpiState),
            5 => Ok(Self::ExecutedRpiRows),
            6 => Ok(Self::CandidateEnd),
            _ => Err("unknown candidate frame kind".into()),
        }
    }
}

/// Payload already occupies the single frame buffer. No second frame allocation.
pub(super) fn seal(
    buffer: &mut [u8; MAX_FRAME],
    sequence: u64,
    kind: CandidateFrameKind,
    length: usize,
) -> Result<usize, String> {
    if length > MAX_PAYLOAD || sequence == 0 {
        return Err("candidate frame bounds".into());
    }
    let total = OVERHEAD + length;
    buffer[..4].copy_from_slice(&((total - 4) as u32).to_le_bytes());
    buffer[4..12].copy_from_slice(&sequence.to_le_bytes());
    buffer[12..14].copy_from_slice(&(kind as u16).to_le_bytes());
    buffer[14..18].copy_from_slice(&1u32.to_le_bytes());
    buffer[18..22].copy_from_slice(&(length as u32).to_le_bytes());
    let digest = Sha256::digest(&buffer[..total - 32]);
    buffer[total - 32..total].copy_from_slice(&digest);
    Ok(total)
}

pub(super) fn verify(bytes: &[u8], sequence: u64) -> Result<(CandidateFrameKind, &[u8]), String> {
    if !(OVERHEAD..=MAX_FRAME).contains(&bytes.len())
        || u32::from_le_bytes(bytes[..4].try_into().unwrap()) as usize != bytes.len() - 4
        || u64::from_le_bytes(bytes[4..12].try_into().unwrap()) != sequence
        || u32::from_le_bytes(bytes[14..18].try_into().unwrap()) != 1
        || u32::from_le_bytes(bytes[18..22].try_into().unwrap()) as usize != bytes.len() - OVERHEAD
        || Sha256::digest(&bytes[..bytes.len() - 32])[..] != bytes[bytes.len() - 32..]
    {
        return Err("invalid candidate frame envelope or checksum".into());
    }
    let kind = CandidateFrameKind::decode(u16::from_le_bytes(bytes[12..14].try_into().unwrap()))?;
    Ok((kind, &bytes[PAYLOAD_START..bytes.len() - 32]))
}

pub(super) fn rows_into(buffer: &mut [u8], rows: &[RpiContinuationRow]) {
    for (dst, row) in buffer.chunks_exact_mut(32).zip(rows) {
        let flags =
            u64::from(row.rpi_quantity.is_some()) | (u64::from(row.missing_provider_quantity) << 1);
        for (word, value) in dst.chunks_exact_mut(8).zip([
            row.receive_time_us,
            row.total_quantity.to_bits(),
            row.rpi_quantity.map_or(0, f64::to_bits),
            flags,
        ]) {
            word.copy_from_slice(&value.to_le_bytes());
        }
    }
}

pub(super) fn row_count(payload: &[u8]) -> Result<u32, String> {
    if payload.is_empty() || payload.len() % 32 != 0 || payload.len() / 32 > MAX_ROW_FRAME {
        return Err("invalid candidate row frame length".into());
    }
    for row in payload.chunks_exact(32) {
        let flags = u64::from_le_bytes(row[24..32].try_into().unwrap());
        if flags & !3 != 0 || (flags & 1 == 0 && row[16..24] != [0; 8]) {
            return Err("invalid candidate row flags or absent value".into());
        }
    }
    Ok((payload.len() / 32) as u32)
}
