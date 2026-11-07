use super::super::cursor::RecordCursor;
use v2_market_observation::positioning::GlobalAccountRatioDetails;

pub(super) fn encode(output: &mut Vec<u8>, value: GlobalAccountRatioDetails) {
    output.extend([14, 1]);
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
        value.long_account_fraction,
        value.short_account_fraction,
    ] {
        super::push_f64(output, number);
    }
}

pub(super) fn decode(cursor: &mut RecordCursor<'_>) -> Result<GlobalAccountRatioDetails, String> {
    if cursor.u8()? != 1 {
        return Err("unsupported global-account raw schema".to_owned());
    }
    Ok(GlobalAccountRatioDetails {
        period_us: cursor.u64()?,
        period_end_us: cursor.u64()?,
        request_started_us: cursor.u64()?,
        request_sequence: cursor.u64()?,
        long_short_ratio: cursor.f64()?,
        long_account_fraction: cursor.f64()?,
        short_account_fraction: cursor.f64()?,
    })
}

#[cfg(test)]
#[path = "global_account_replay_spec.rs"]
mod replay_spec;
#[cfg(test)]
#[path = "global_account_spec.rs"]
mod spec;
