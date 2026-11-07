use serde_json::Value;
use v2_runtime_core::millis_to_micros;

use super::{
    HistoricalOpenInterestBatch, HistoricalOpenInterestRequest, HistoricalOpenInterestRow,
};

const MAX_ROWS: usize = 30;
const MAX_ROW_BYTES: usize = 256;
const MAX_BATCH_BYTES: usize = MAX_ROWS * MAX_ROW_BYTES;

/// Parses and normalizes one bounded historical OI response exactly once.
pub fn parse_historical_open_interest_response(
    body: &str,
    request: &HistoricalOpenInterestRequest,
    request_started_us: u64,
    received_at_us: u64,
) -> Result<HistoricalOpenInterestBatch, String> {
    validate_request(request, request_started_us, received_at_us)?;
    let values = serde_json::from_str::<Value>(body)
        .map_err(|error| format!("invalid historical OI JSON: {error}"))?;
    let values = values
        .as_array()
        .ok_or_else(|| "historical OI response is not an array".to_owned())?;
    if values.len() > usize::from(request.limit) || values.len() > MAX_ROWS {
        return Err("historical OI response exceeds row limit".to_owned());
    }
    let mut rows = Vec::with_capacity(values.len());
    let mut charged_bytes = 0_usize;
    for value in values {
        let symbol = text(value, "symbol")?;
        if symbol != request.symbol {
            return Err("historical OI symbol mismatch".to_owned());
        }
        let open_interest = decimal(value, "sumOpenInterest")?;
        let provider_value = decimal(value, "sumOpenInterestValue")?;
        if !finite_nonnegative(open_interest) || !finite_nonnegative(provider_value) {
            return Err("invalid historical OI value".to_owned());
        }
        let period_end_us = millis_to_micros(integer(value, "timestamp")?)
            .map_err(|_| "historical OI timestamp overflows".to_owned())?;
        if period_end_us > received_at_us.saturating_add(request.future_tolerance_us) {
            return Err("historical OI period ends beyond future tolerance".to_owned());
        }
        let row_charge = charged_historical_row_bytes(symbol.len(), request.period.len())
            .ok_or_else(|| "historical OI row exceeds byte limit".to_owned())?;
        charged_bytes = charged_bytes
            .checked_add(row_charge)
            .filter(|bytes| *bytes <= MAX_BATCH_BYTES)
            .ok_or_else(|| "historical OI batch exceeds byte limit".to_owned())?;
        rows.push(HistoricalOpenInterestRow {
            symbol: symbol.to_owned(),
            period: request.period.clone(),
            open_interest_compatibility_base: open_interest,
            provider_reported_value: provider_value,
            period_end_us,
            request_started_us,
            received_at_us,
            source_revision: request.source_revision,
            source_fingerprint: request.source_fingerprint,
            sampler_generation: request.sampler_generation,
            request_sequence: request.request_sequence,
        });
    }
    rows.sort_unstable_by_key(|row| row.period_end_us);
    if rows
        .windows(2)
        .any(|pair| pair[0].period_end_us == pair[1].period_end_us)
    {
        return Err("duplicate historical OI period".to_owned());
    }
    Ok(HistoricalOpenInterestBatch {
        rows: rows.into_boxed_slice(),
        request_started_us,
        received_at_us,
        source_revision: request.source_revision,
        source_fingerprint: request.source_fingerprint,
        sampler_generation: request.sampler_generation,
        request_sequence: request.request_sequence,
        charged_bytes,
    })
}

/// Exact retained-row charge; values above the declared row budget fail closed.
#[must_use]
pub fn charged_historical_row_bytes(symbol_len: usize, period_len: usize) -> Option<usize> {
    std::mem::size_of::<HistoricalOpenInterestRow>()
        .checked_add(symbol_len)?
        .checked_add(period_len)
        .filter(|bytes| *bytes <= MAX_ROW_BYTES)
}

fn validate_request(
    request: &HistoricalOpenInterestRequest,
    request_started_us: u64,
    received_at_us: u64,
) -> Result<(), String> {
    if request.symbol.trim().is_empty()
        || request.period != "5m"
        || request.limit == 0
        || usize::from(request.limit) > MAX_ROWS
        || request.sampler_generation == 0
        || received_at_us < request_started_us
    {
        return Err("invalid historical OI request".to_owned());
    }
    Ok(())
}

fn text<'a>(value: &'a Value, key: &str) -> Result<&'a str, String> {
    value
        .get(key)
        .and_then(Value::as_str)
        .ok_or_else(|| format!("missing historical OI text field {key}"))
}

fn decimal(value: &Value, key: &str) -> Result<f64, String> {
    text(value, key)?
        .parse::<f64>()
        .map_err(|error| format!("invalid historical OI decimal {key}: {error}"))
}

fn integer(value: &Value, key: &str) -> Result<u64, String> {
    value
        .get(key)
        .and_then(Value::as_u64)
        .ok_or_else(|| format!("missing historical OI integer field {key}"))
}

fn finite_nonnegative(value: f64) -> bool {
    value.is_finite() && value >= 0.0
}
