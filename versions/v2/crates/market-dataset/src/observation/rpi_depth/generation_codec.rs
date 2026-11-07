use super::{
    RpiDepthGenerationMetadata, RpiDepthGenerationReason, RpiDepthGenerationRecord,
    cursor::{
        RpiCursor, decode_grid, decode_identity, encode_grid, encode_identity, push_option_u64,
        push_u64,
    },
    cursor_provenance::{decode_grid_provenance, encode_grid_provenance},
};

pub(super) fn encode_generation(
    output: &mut Vec<u8>,
    value: &RpiDepthGenerationRecord,
) -> Result<(), String> {
    let RpiDepthGenerationMetadata::Exact { grid, provenance } = value.metadata else {
        return Err("new RPI generation requires exact grid provenance".to_owned());
    };
    encode_identity(output, value.identity)?;
    push_option_u64(output, value.previous_generation);
    push_u64(output, value.transition_time_us);
    output.push(reason_code(value.reason));
    encode_grid(output, grid);
    encode_grid_provenance(output, provenance)
}

pub(super) fn decode_generation(
    cursor: &mut RpiCursor<'_>,
    exact: bool,
) -> Result<RpiDepthGenerationRecord, String> {
    let identity = decode_identity(cursor)?;
    let previous_generation = cursor.option_u64()?;
    let transition_time_us = cursor.u64()?;
    let reason = reason_from_code(cursor.u8()?)?;
    let metadata = if exact {
        RpiDepthGenerationMetadata::Exact {
            grid: decode_grid(cursor)?,
            provenance: decode_grid_provenance(cursor)?,
        }
    } else {
        RpiDepthGenerationMetadata::LegacyUnavailable
    };
    Ok(RpiDepthGenerationRecord {
        identity,
        previous_generation,
        transition_time_us,
        reason,
        metadata,
    })
}

const fn reason_code(value: RpiDepthGenerationReason) -> u8 {
    match value {
        RpiDepthGenerationReason::Started => 1,
        RpiDepthGenerationReason::Recovery => 2,
    }
}

fn reason_from_code(code: u8) -> Result<RpiDepthGenerationReason, String> {
    match code {
        1 => Ok(RpiDepthGenerationReason::Started),
        2 => Ok(RpiDepthGenerationReason::Recovery),
        _ => Err("unknown RPI generation reason".to_owned()),
    }
}
