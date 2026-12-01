//! Closed version-one metadata codes; no provider payload parsing or unit changes.
use super::*;
use crate::observation::cursor::RecordCursor;
use v2_market_observation::{PointProducerKind as P, PointTimeBasis as T};

const MAX_CONTEXT_BYTES: usize = 128;

pub(super) fn encode(context: &RecordedInputContext) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::with_capacity(MAX_CONTEXT_BYTES);
    bytes.extend(context.recorded_at_us.to_le_bytes());
    bytes.push(
        u8::from(context.point.is_some())
            | (u8::from(context.rpi.is_some()) << 1)
            | (u8::from(context.quality_application.is_some()) << 2),
    );
    if let Some(point) = context.point {
        bytes.push(match point.producer {
            P::Unbound => 0,
            P::StreamingMark => 1,
            P::CurrentOpenInterest => 2,
            P::CurrentOpenInterestQuality => 3,
        });
        bytes.push(match point.time_basis {
            T::Unknown => 0,
            T::Provider => 1,
            T::ReceiveFallback => 2,
            T::LocalObservation => 3,
        });
        push_option(&mut bytes, point.gap_revision);
        push_option(&mut bytes, point.scope_gap_revision);
    }
    if let Some(rpi) = context.rpi {
        bytes.extend(rpi.window_us.to_le_bytes());
        bytes.extend(
            u64::try_from(rpi.capacity)
                .map_err(|_| "unrepresentable RPI capacity")?
                .to_le_bytes(),
        );
        push_option(&mut bytes, rpi.application_ordinal);
        bytes.extend(rpi.quantity_formula.code().to_le_bytes());
        bytes.extend(rpi.share_formula.code().to_le_bytes());
        bytes.push(match rpi.outcome {
            RecordedRpiOutcome::Applied => 1,
            RecordedRpiOutcome::AppliedOverflow => 2,
        });
    }
    if let Some(quality) = context.quality_application {
        bytes.push(match quality {
            RecordedQualityApplication::Applied => 1,
            RecordedQualityApplication::Refused => 2,
        });
    }
    Ok(bytes)
}

pub(super) fn decode(bytes: &[u8]) -> Result<RecordedInputContext, String> {
    if bytes.len() > MAX_CONTEXT_BYTES {
        return Err("oversized recorded input context".into());
    }
    let mut cursor = RecordCursor::new(bytes);
    let recorded_at_us = cursor.u64()?;
    let flags = cursor.u8()?;
    if flags & !7 != 0 {
        return Err("unknown recorded input flags".into());
    }
    let point = if flags & 1 == 0 {
        None
    } else {
        Some(PointInputProvenance {
            producer: match cursor.u8()? {
                0 => P::Unbound,
                1 => P::StreamingMark,
                2 => P::CurrentOpenInterest,
                3 => P::CurrentOpenInterestQuality,
                _ => return Err("unknown recorded point producer".into()),
            },
            time_basis: match cursor.u8()? {
                0 => T::Unknown,
                1 => T::Provider,
                2 => T::ReceiveFallback,
                3 => T::LocalObservation,
                _ => return Err("unknown original point clock basis".into()),
            },
            gap_revision: read_option(&mut cursor)?,
            scope_gap_revision: read_option(&mut cursor)?,
        })
    };
    let rpi = if flags & 2 == 0 {
        None
    } else {
        Some(RecordedRpiContext {
            window_us: cursor.u64()?,
            capacity: usize::try_from(cursor.u64()?).map_err(|_| "unrepresentable RPI capacity")?,
            application_ordinal: read_option(&mut cursor)?,
            quantity_formula: FormulaId::from_code(cursor.u16()?)
                .map_err(|_| "unknown RPI quantity formula")?,
            share_formula: FormulaId::from_code(cursor.u16()?)
                .map_err(|_| "unknown RPI share formula")?,
            outcome: match cursor.u8()? {
                1 => RecordedRpiOutcome::Applied,
                2 => RecordedRpiOutcome::AppliedOverflow,
                _ => return Err("unknown RPI application outcome".into()),
            },
        })
    };
    let quality_application = if flags & 4 == 0 {
        None
    } else {
        Some(match cursor.u8()? {
            1 => RecordedQualityApplication::Applied,
            2 => RecordedQualityApplication::Refused,
            _ => return Err("unknown quality application".into()),
        })
    };
    if cursor.remaining() != 0 {
        return Err("trailing recorded input bytes".into());
    }
    Ok(RecordedInputContext {
        recorded_at_us,
        point,
        rpi,
        quality_application,
    })
}

fn push_option(bytes: &mut Vec<u8>, value: Option<u64>) {
    bytes.push(u8::from(value.is_some()));
    if let Some(value) = value {
        bytes.extend(value.to_le_bytes());
    }
}
fn read_option(cursor: &mut RecordCursor<'_>) -> Result<Option<u64>, String> {
    match cursor.u8()? {
        0 => Ok(None),
        1 => Ok(Some(cursor.u64()?)),
        _ => Err("invalid optional recording counter".into()),
    }
}
