//! The pressure line of a `direction-record-v4`: the band the price was
//! visiting and how it was pushed, or `-` when it visited none.
use v2_direction_host::PressureRow;

use crate::codec::{NONE, RecordError, maybe, parse_maybe, parse_real, real};

pub(crate) fn pressure(row: Option<PressureRow>) -> String {
    row.map_or_else(
        || NONE.to_owned(),
        |row| {
            [
                real(row.low_price),
                real(row.high_price),
                row.from.to_string(),
                row.elapsed_us.to_string(),
                real(row.pushed_quote),
                real(row.push_rate),
                maybe(row.depth_quote),
                maybe(row.refill_ratio),
            ]
            .join("\t")
        },
    )
}

pub(crate) fn parse_pressure(line: &str) -> Result<Option<PressureRow>, RecordError> {
    if line == NONE {
        return Ok(None);
    }
    let words: Vec<&str> = line.split('\t').collect();
    let [low, high, from, elapsed, pushed, rate, depth, ratio] = words[..] else {
        return Err(RecordError::Malformed("pressure"));
    };
    let bad = |_| RecordError::Malformed("pressure");
    Ok(Some(PressureRow {
        low_price: parse_real(low, "pressure")?,
        high_price: parse_real(high, "pressure")?,
        from: from.parse().map_err(bad)?,
        elapsed_us: elapsed.parse().map_err(bad)?,
        pushed_quote: parse_real(pushed, "pressure")?,
        push_rate: parse_real(rate, "pressure")?,
        depth_quote: parse_maybe(depth, "pressure")?,
        refill_ratio: parse_maybe(ratio, "pressure")?,
    }))
}

#[cfg(test)]
#[path = "pressure_codec_spec.rs"]
mod spec;
