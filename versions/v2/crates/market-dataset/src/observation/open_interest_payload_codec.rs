use v2_market_observation::{
    HistoricalOpenInterestPeriod, LimitationSet, ObservationFamily, ObservationPayload,
    OpenInterestLatencyQuality, OpenInterestSourceQuality, ProviderReportedValueUnit,
    ProviderSampleIdentity,
};

use super::cursor::RecordCursor;

pub(super) fn encode(output: &mut Vec<u8>, payload: ObservationPayload) {
    match payload {
        ObservationPayload::HistoricalOpenInterest {
            open_interest_compatibility_base,
            provider_reported_value,
            provider_value_unit,
            period,
            request_started_us,
            request_sequence,
            late_by_us,
        } => {
            output.extend([10, 1, provider_value_unit.code(), period.code()]);
            push_f64(output, open_interest_compatibility_base);
            push_f64(output, provider_reported_value);
            for value in [request_started_us, request_sequence, late_by_us] {
                push_u64(output, value);
            }
        }
        ObservationPayload::OpenInterestSourceQuality(value) => {
            output.extend([11, 1, value.availability.code()]);
            for field in [
                value.samples,
                value.requests,
                value.rate_limits,
                value.failures,
                u64::try_from(value.queue_capacity).unwrap_or(u64::MAX),
                u64::try_from(value.queue_depth).unwrap_or(u64::MAX),
                u64::try_from(value.queue_high_water).unwrap_or(u64::MAX),
                value.dropped_outputs,
                value.backoff_us,
            ] {
                push_u64(output, field);
            }
            push_option_u64(output, value.observed_cadence_us);
            let latency = value.request_latency;
            push_option_u64(output, latency.current_us);
            push_u64(output, u64::try_from(latency.count).unwrap_or(u64::MAX));
            for value in [
                latency.p50_us,
                latency.p95_us,
                latency.p99_us,
                latency.max_us,
            ] {
                push_option_u64(output, value);
            }
            push_u64(output, latency.rejected_samples);
        }
        _ => unreachable!("open-interest codec received another payload"),
    }
}

pub(super) fn decode(
    code: u8,
    cursor: &mut RecordCursor<'_>,
    family: ObservationFamily,
    identity: ProviderSampleIdentity,
    limitations: LimitationSet,
) -> Result<ObservationPayload, String> {
    match code {
        10 if family == ObservationFamily::HistoricalOpenInterest => decode_historical(cursor),
        11 if matches!(
            family,
            ObservationFamily::CurrentOpenInterest | ObservationFamily::HistoricalOpenInterest
        ) =>
        {
            decode_quality(cursor, family, identity, limitations)
        }
        _ => Err("open-interest payload has incompatible family".to_owned()),
    }
}

fn decode_historical(cursor: &mut RecordCursor<'_>) -> Result<ObservationPayload, String> {
    if cursor.u8()? != 1 || cursor.u8()? != ProviderReportedValueUnit::Unspecified.code() {
        return Err("unsupported historical OI payload schema or unit".to_owned());
    }
    Ok(ObservationPayload::HistoricalOpenInterest {
        provider_value_unit: ProviderReportedValueUnit::Unspecified,
        period: HistoricalOpenInterestPeriod::from_code(cursor.u8()?).map_err(code_error)?,
        open_interest_compatibility_base: cursor.f64()?,
        provider_reported_value: cursor.f64()?,
        request_started_us: cursor.u64()?,
        request_sequence: cursor.u64()?,
        late_by_us: cursor.u64()?,
    })
}

fn decode_quality(
    cursor: &mut RecordCursor<'_>,
    family: ObservationFamily,
    identity: ProviderSampleIdentity,
    limitations: LimitationSet,
) -> Result<ObservationPayload, String> {
    if cursor.u8()? != 1 {
        return Err("unsupported open-interest quality schema".to_owned());
    }
    let availability = v2_market_observation::ObservationAvailability::from_code(cursor.u8()?)
        .map_err(code_error)?;
    let samples = cursor.u64()?;
    let requests = cursor.u64()?;
    let rate_limits = cursor.u64()?;
    let failures = cursor.u64()?;
    let queue_capacity = usize_value(cursor, "OI quality queue capacity")?;
    let queue_depth = usize_value(cursor, "OI quality queue depth")?;
    let queue_high_water = usize_value(cursor, "OI quality queue high-water")?;
    let dropped_outputs = cursor.u64()?;
    let backoff_us = cursor.u64()?;
    let observed_cadence_us = cursor.option_u64()?;
    let request_latency = OpenInterestLatencyQuality {
        current_us: cursor.option_u64()?,
        count: usize_value(cursor, "OI quality latency count")?,
        p50_us: cursor.option_u64()?,
        p95_us: cursor.option_u64()?,
        p99_us: cursor.option_u64()?,
        max_us: cursor.option_u64()?,
        rejected_samples: cursor.u64()?,
    };
    Ok(ObservationPayload::OpenInterestSourceQuality(
        OpenInterestSourceQuality {
            family,
            identity,
            samples,
            requests,
            rate_limits,
            failures,
            queue_capacity,
            queue_depth,
            queue_high_water,
            dropped_outputs,
            backoff_us,
            observed_cadence_us,
            request_latency,
            availability,
            limitations,
        },
    ))
}

fn usize_value(cursor: &mut RecordCursor<'_>, label: &str) -> Result<usize, String> {
    usize::try_from(cursor.u64()?).map_err(|_| format!("{label} overflows usize"))
}

fn code_error(error: v2_market_observation::IdentityError) -> String {
    format!("invalid open-interest payload identity: {error:?}")
}

fn push_u64(output: &mut Vec<u8>, value: u64) {
    output.extend(value.to_le_bytes());
}

fn push_f64(output: &mut Vec<u8>, value: f64) {
    output.extend(value.to_bits().to_le_bytes());
}

fn push_option_u64(output: &mut Vec<u8>, value: Option<u64>) {
    output.push(u8::from(value.is_some()));
    push_u64(output, value.unwrap_or_default());
}
