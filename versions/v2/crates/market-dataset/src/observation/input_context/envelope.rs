use super::{RecordedInputContext, codec};
use crate::observation::{MAX_OBSERVATION_RECORD_BYTES, cursor::RecordCursor};
pub(super) const MAGIC: &[u8; 8] = b"V2CTX001";
const VERSION: u16 = 1;
const HEADER_BYTES: usize = 16;

pub(crate) fn wrap(mut legacy: Vec<u8>, context: &RecordedInputContext) -> Result<Vec<u8>, String> {
    if legacy.get(..4)
        != Some(
            v2_market_observation::OBSERVATION_SCHEMA_VERSION
                .to_le_bytes()
                .as_slice(),
        )
    {
        return Err("input envelope requires exactly one legacy body".into());
    }
    let encoded = codec::encode(context)?;
    let original_len = legacy.len();
    let total = original_len
        .checked_add(HEADER_BYTES)
        .and_then(|n| n.checked_add(encoded.len()))
        .filter(|n| *n <= MAX_OBSERVATION_RECORD_BYTES)
        .ok_or("input envelope exceeds 16 KiB")?;
    legacy.resize(total, 0);
    legacy.copy_within(..original_len, HEADER_BYTES);
    legacy[..8].copy_from_slice(MAGIC);
    legacy[8..10].copy_from_slice(&VERSION.to_le_bytes());
    legacy[10..14].copy_from_slice(
        &u32::try_from(original_len)
            .map_err(|_| "legacy body too large")?
            .to_le_bytes(),
    );
    legacy[14..16].copy_from_slice(
        &u16::try_from(encoded.len())
            .map_err(|_| "context too large")?
            .to_le_bytes(),
    );
    legacy[HEADER_BYTES + original_len..].copy_from_slice(&encoded);
    Ok(legacy)
}
pub(crate) fn split(bytes: &[u8]) -> Result<(&[u8], Option<RecordedInputContext>), String> {
    if bytes.len() > MAX_OBSERVATION_RECORD_BYTES {
        return Err("input record exceeds 16 KiB".into());
    }
    if !bytes.starts_with(MAGIC) {
        return Ok((bytes, None));
    }
    let mut cursor = RecordCursor::new(&bytes[8..]);
    if cursor.u16()? != VERSION {
        return Err("unsupported input envelope version".into());
    }
    let legacy_len = cursor.u32()? as usize;
    let context_len = usize::from(cursor.u16()?);
    let legacy = cursor.take(legacy_len)?;
    if legacy.get(..4)
        != Some(
            v2_market_observation::OBSERVATION_SCHEMA_VERSION
                .to_le_bytes()
                .as_slice(),
        )
    {
        return Err("nested or nonlegacy input envelope body".into());
    }
    let context = codec::decode(cursor.take(context_len)?)?;
    if cursor.remaining() != 0 {
        return Err("trailing input envelope bytes".into());
    }
    Ok((legacy, Some(context)))
}
