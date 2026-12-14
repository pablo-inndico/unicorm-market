use super::super::cursor::RecordCursor;
use v2_market_observation::positioning::top_position::TopTraderPositionRatioDetails;

pub(super) fn encode(output: &mut Vec<u8>, value: TopTraderPositionRatioDetails) {
    output.extend([18, 1]);
    for number in [
        value.period_us,
        value.period_end_us,
        value.request_started_us,
        value.request_sequence,
    ] {
        super::push_u64(output, number);
    }
    for number in [
        value.long_short_ratio,
        value.long_position_fraction,
        value.short_position_fraction,
    ] {
        super::push_f64(output, number);
    }
}

pub(super) fn decode(
    cursor: &mut RecordCursor<'_>,
) -> Result<TopTraderPositionRatioDetails, String> {
    if cursor.u8()? != 1 {
        return Err("unsupported top-position raw schema".to_owned());
    }
    Ok(TopTraderPositionRatioDetails {
        period_us: cursor.u64()?,
        period_end_us: cursor.u64()?,
        request_started_us: cursor.u64()?,
        request_sequence: cursor.u64()?,
        long_short_ratio: cursor.f64()?,
        long_position_fraction: cursor.f64()?,
        short_position_fraction: cursor.f64()?,
    })
}

#[cfg(test)]
#[path = "top_position_spec.rs"]
mod spec;
