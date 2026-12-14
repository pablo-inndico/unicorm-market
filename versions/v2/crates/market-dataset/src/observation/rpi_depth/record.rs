use v2_market_observation::{
    RpiDepthDelta, RpiDepthLossLineage, RpiDepthObservation, SourceIdentity,
};

use super::{
    RpiDepthQualityRecord, RpiDepthRecord,
    cursor::{
        RpiCursor, decode_identity, decode_quality, decode_snapshot, encode_identity,
        encode_quality, encode_snapshot, push_option_u64, push_u32, push_u64,
    },
    cursor_provenance::{decode_grid_provenance, encode_grid_provenance},
    generation_codec::{decode_generation, encode_generation},
    validation::{loss_code, loss_from_code, validate_record},
};

const SEGMENT_MAGIC: &[u8; 8] = b"V2RPI001";
pub const RPI_DEPTH_SEGMENT_SCHEMA_VERSION: u32 = 1;

#[path = "row_budget.rs"]
mod row_budget;
pub(super) use row_budget::encoding_plan;

pub(crate) fn new_rpi_depth_segment(capacity: usize) -> Vec<u8> {
    let mut output = Vec::with_capacity(capacity);
    output.extend_from_slice(SEGMENT_MAGIC);
    push_u32(&mut output, RPI_DEPTH_SEGMENT_SCHEMA_VERSION);
    push_u32(&mut output, 0);
    output
}

pub(crate) fn append_rpi_depth_row(
    output: &mut Vec<u8>,
    row: &[u8],
    max_bytes: usize,
) -> Result<(), String> {
    let projected = output
        .len()
        .checked_add(4)
        .and_then(|value| value.checked_add(row.len()))
        .ok_or_else(|| "RPI segment byte overflow".to_owned())?;
    if projected > max_bytes {
        return Err("RPI segment byte limit exceeded".to_owned());
    }
    let count = u32::from_le_bytes(
        output[12..16]
            .try_into()
            .map_err(|_| "invalid RPI segment header")?,
    )
    .checked_add(1)
    .ok_or_else(|| "too many RPI records".to_owned())?;
    push_u32(
        output,
        u32::try_from(row.len()).map_err(|_| "RPI record too large")?,
    );
    output.extend_from_slice(row);
    output[12..16].copy_from_slice(&count.to_le_bytes());
    Ok(())
}

pub fn encode_rpi_depth_segment(
    records: &[RpiDepthRecord],
    max_bytes: usize,
) -> Result<Vec<u8>, String> {
    let mut output = new_rpi_depth_segment(256);
    for record in records {
        let body = encode_rpi_depth_row(record)?;
        append_rpi_depth_row(&mut output, &body, max_bytes)?;
    }
    Ok(output)
}

pub fn decode_rpi_depth_segment(
    bytes: &[u8],
    max_bytes: usize,
) -> Result<Vec<RpiDepthRecord>, String> {
    if bytes.len() > max_bytes || !bytes.starts_with(SEGMENT_MAGIC) {
        return Err("unsupported or oversized RPI segment schema".to_owned());
    }
    let mut cursor = RpiCursor::new(&bytes[SEGMENT_MAGIC.len()..]);
    if cursor.u32()? != RPI_DEPTH_SEGMENT_SCHEMA_VERSION {
        return Err("unsupported RPI segment schema".to_owned());
    }
    let count = cursor.u32()? as usize;
    if count > bytes.len() / 5 {
        return Err("invalid RPI segment record count".to_owned());
    }
    let mut records = Vec::with_capacity(count.min(1_024));
    for _ in 0..count {
        let length = cursor.u32()? as usize;
        records.push(decode_rpi_depth_row(cursor.take(length)?)?);
    }
    if cursor.remaining() != 0 {
        return Err("trailing RPI segment bytes".to_owned());
    }
    Ok(records)
}

pub(crate) fn encode_rpi_depth_row(record: &RpiDepthRecord) -> Result<Vec<u8>, String> {
    let plan = encoding_plan(record)?;
    encode_prevalidated_row(record, plan.encoded_bytes)
}

/// Caller retains the unchanged record validated by encoding_plan.
pub(super) fn encode_prevalidated_row(
    record: &RpiDepthRecord,
    capacity: usize,
) -> Result<Vec<u8>, String> {
    let mut output = Vec::with_capacity(capacity);
    match record {
        RpiDepthRecord::Observation(RpiDepthObservation::Snapshot(value)) => {
            if value.grid_provenance.is_none() {
                return Err("new RPI snapshot requires grid provenance".to_owned());
            }
            output.push(7);
            encode_identity(&mut output, value.identity)?;
            encode_snapshot(&mut output, value)?;
        }
        RpiDepthRecord::Observation(RpiDepthObservation::Delta(value)) => {
            if value.grid_provenance.is_none() {
                return Err("new RPI delta requires grid provenance".to_owned());
            }
            output.push(8);
            encode_identity(&mut output, value.identity)?;
            encode_delta(&mut output, value)?;
        }
        RpiDepthRecord::Loss(value) => {
            output.push(3);
            encode_loss(&mut output, value);
        }
        RpiDepthRecord::Generation(value) => {
            output.push(6);
            encode_generation(&mut output, value)?;
        }
        RpiDepthRecord::Quality(value) => {
            output.push(5);
            encode_identity(&mut output, value.identity)?;
            push_u64(&mut output, value.measured_at_us);
            push_u64(&mut output, value.apply_ordinal);
            encode_quality(&mut output, value.quality)?;
        }
    }
    if output.len() != capacity || output.capacity() != capacity {
        return Err("RPI encoding plan capacity mismatch".to_owned());
    }
    Ok(output)
}

pub(crate) fn decode_rpi_depth_row(bytes: &[u8]) -> Result<RpiDepthRecord, String> {
    let mut cursor = RpiCursor::new(bytes);
    let record = match cursor.u8()? {
        1 => {
            let identity = decode_identity(&mut cursor)?;
            RpiDepthRecord::Observation(RpiDepthObservation::Snapshot(decode_snapshot(
                &mut cursor,
                identity,
                false,
            )?))
        }
        2 => {
            let identity = decode_identity(&mut cursor)?;
            RpiDepthRecord::Observation(RpiDepthObservation::Delta(decode_delta(
                &mut cursor,
                identity,
                false,
            )?))
        }
        3 => RpiDepthRecord::Loss(decode_loss(&mut cursor)?),
        4 => RpiDepthRecord::Generation(decode_generation(&mut cursor, false)?),
        5 => {
            let identity = decode_identity(&mut cursor)?;
            RpiDepthRecord::Quality(RpiDepthQualityRecord {
                identity,
                measured_at_us: cursor.u64()?,
                apply_ordinal: cursor.u64()?,
                quality: decode_quality(&mut cursor)?,
            })
        }
        6 => RpiDepthRecord::Generation(decode_generation(&mut cursor, true)?),
        7 => {
            let identity = decode_identity(&mut cursor)?;
            RpiDepthRecord::Observation(RpiDepthObservation::Snapshot(decode_snapshot(
                &mut cursor,
                identity,
                true,
            )?))
        }
        8 => {
            let identity = decode_identity(&mut cursor)?;
            RpiDepthRecord::Observation(RpiDepthObservation::Delta(decode_delta(
                &mut cursor,
                identity,
                true,
            )?))
        }
        _ => return Err("unknown RPI record code".to_owned()),
    };
    if cursor.remaining() != 0 {
        return Err("trailing RPI record bytes".to_owned());
    }
    validate_record(&record)?;
    Ok(record)
}

fn encode_delta(output: &mut Vec<u8>, value: &RpiDepthDelta) -> Result<(), String> {
    for number in [
        value.event_time_us,
        value.transaction_time_us,
        value.first_update_id,
        value.final_update_id,
        value.previous_final_update_id,
        value.transport_receive_time_us,
        value.admission_time_us,
        value.apply_ordinal,
    ] {
        push_u64(output, number);
    }
    super::cursor::encode_grid(output, value.grid);
    encode_grid_provenance(
        output,
        value
            .grid_provenance
            .ok_or_else(|| "new RPI delta requires grid provenance".to_owned())?,
    )?;
    super::cursor::encode_levels(output, &value.bids)?;
    super::cursor::encode_levels(output, &value.asks)
}

fn decode_delta(
    cursor: &mut RpiCursor<'_>,
    identity: SourceIdentity,
    with_provenance: bool,
) -> Result<RpiDepthDelta, String> {
    let event_time_us = cursor.u64()?;
    let transaction_time_us = cursor.u64()?;
    let first_update_id = cursor.u64()?;
    let final_update_id = cursor.u64()?;
    let previous_final_update_id = cursor.u64()?;
    let transport_receive_time_us = cursor.u64()?;
    let admission_time_us = cursor.u64()?;
    let apply_ordinal = cursor.u64()?;
    let grid = super::cursor::decode_grid(cursor)?;
    let grid_provenance = with_provenance
        .then(|| decode_grid_provenance(cursor))
        .transpose()?;
    Ok(RpiDepthDelta {
        identity,
        event_time_us,
        transaction_time_us,
        first_update_id,
        final_update_id,
        previous_final_update_id,
        transport_receive_time_us,
        admission_time_us,
        apply_ordinal,
        grid,
        grid_provenance,
        bids: super::cursor::decode_levels(cursor)?,
        asks: super::cursor::decode_levels(cursor)?,
    })
}

fn encode_loss(output: &mut Vec<u8>, value: &RpiDepthLossLineage) {
    output.push(loss_code(value.cause));
    for option in [
        value.expected_previous_u,
        value.observed_pu,
        value.observed_first_u,
        value.observed_final_u,
        value.snapshot_update_id,
    ] {
        push_option_u64(output, option);
    }
    for number in [
        value.source_generation,
        value.apply_ordinal,
        value.transport_receive_time_us,
        value.admission_time_us,
    ] {
        push_u64(output, number);
    }
}

fn decode_loss(cursor: &mut RpiCursor<'_>) -> Result<RpiDepthLossLineage, String> {
    let cause = loss_from_code(cursor.u8()?)?;
    Ok(RpiDepthLossLineage {
        cause,
        expected_previous_u: cursor.option_u64()?,
        observed_pu: cursor.option_u64()?,
        observed_first_u: cursor.option_u64()?,
        observed_final_u: cursor.option_u64()?,
        snapshot_update_id: cursor.option_u64()?,
        source_generation: cursor.u64()?,
        apply_ordinal: cursor.u64()?,
        transport_receive_time_us: cursor.u64()?,
        admission_time_us: cursor.u64()?,
    })
}
