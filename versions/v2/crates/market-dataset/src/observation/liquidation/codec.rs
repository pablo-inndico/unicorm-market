use super::{
    LiquidationQualityInputs, LiquidationQualityRead, LiquidationRecordContext,
    context_shape_valid, view_codec,
};
use crate::observation::cursor::RecordCursor;
const TAG: [u8; 2] = *b"L1";
const SCHEMA: u16 = 1;
pub(in crate::observation) fn encode_context(
    output: &mut Vec<u8>,
    context: Option<LiquidationRecordContext>,
) -> Result<(), String> {
    let Some(c) = context else {
        return Ok(());
    };
    if !context_shape_valid(&c) {
        return Err("invalid liquidation context".into());
    }
    let mut body = Vec::with_capacity(512);
    body.extend(SCHEMA.to_le_bytes());
    for value in [
        c.ordinal,
        c.pre_input_assessed_at_us,
        c.refresh_at_us,
        c.owner_generation,
    ] {
        body.extend(value.to_le_bytes());
    }
    body.push(c.quality.read.code());
    for v in [
        c.quality.loss_generation,
        c.quality.loss_receive_time_us,
        c.quality.opaque_generation,
        c.quality.missing_input_at_us,
        c.quality.invalid_input_at_us,
    ] {
        body.extend(v.to_le_bytes());
    }
    view_codec::encode(&mut body, c.result)?;
    output.extend(TAG);
    output.extend((body.len() as u32).to_le_bytes());
    output.extend(body);
    Ok(())
}
pub(in crate::observation) fn decode_context(
    cursor: &mut RecordCursor<'_>,
) -> Result<Option<LiquidationRecordContext>, String> {
    if cursor.remaining() == 0 {
        return Ok(None);
    }
    if cursor.take(2)? != TAG {
        return Err("unknown liquidation context trailer".into());
    }
    let len = cursor.u32()? as usize;
    let mut c = RecordCursor::new(cursor.take(len)?);
    if c.u16()? != SCHEMA {
        return Err("unsupported liquidation context schema".into());
    }
    let ordinal = c.u64()?;
    let pre_input_assessed_at_us = c.u64()?;
    let refresh_at_us = c.u64()?;
    let owner_generation = c.u64()?;
    let quality = LiquidationQualityInputs {
        read: LiquidationQualityRead::from_code(c.u8()?)?,
        loss_generation: c.u64()?,
        loss_receive_time_us: c.u64()?,
        opaque_generation: c.u64()?,
        missing_input_at_us: c.u64()?,
        invalid_input_at_us: c.u64()?,
    };
    let result = view_codec::decode(&mut c)?;
    let ctx = LiquidationRecordContext {
        ordinal,
        pre_input_assessed_at_us,
        refresh_at_us,
        owner_generation,
        quality,
        result,
    };
    if c.remaining() != 0 || !context_shape_valid(&ctx) {
        return Err("invalid liquidation context".into());
    }
    Ok(Some(ctx))
}
