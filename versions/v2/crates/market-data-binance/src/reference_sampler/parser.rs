use serde_json::Value;
use v2_runtime_core::millis_to_micros;

use super::{
    FundingPolicyDisposition, FundingPolicyRequest, FundingPolicySample, ProviderBasisRequest,
    ProviderBasisResponse,
};

/// Parses the adjustment-only funding-policy endpoint once at the adapter boundary.
pub fn parse_funding_policy_response(
    body: &str,
    request: &FundingPolicyRequest,
    request_started_us: u64,
    received_at_us: u64,
) -> Result<FundingPolicyDisposition, String> {
    validate_request_times(request_started_us, received_at_us)?;
    let rows = array(body)?;
    let mut matching = None;
    for row in &rows {
        let symbol = text(row, "symbol")?;
        let cap = decimal(row, "adjustedFundingRateCap")?;
        let floor = decimal(row, "adjustedFundingRateFloor")?;
        let interval = integer(row, "fundingIntervalHours")?;
        row.get("disclaimer")
            .and_then(Value::as_bool)
            .ok_or_else(|| "invalid funding-policy disclaimer".to_owned())?;
        if !cap.is_finite() || !floor.is_finite() || cap < floor || interval == 0 {
            return Err("invalid funding-policy values".to_owned());
        }
        let interval =
            u32::try_from(interval).map_err(|_| "funding interval exceeds u32".to_owned())?;
        if symbol == request.symbol {
            if matching.is_some() {
                return Err("duplicate funding-policy symbol".to_owned());
            }
            matching = Some(FundingPolicySample {
                symbol: symbol.to_owned(),
                adjusted_rate_cap: cap,
                adjusted_rate_floor: floor,
                funding_interval_hours: interval,
                request_started_us,
                received_at_us,
                source_revision: request.source_revision,
                source_fingerprint: request.source_fingerprint,
                sampler_generation: request.sampler_generation,
                request_sequence: request.request_sequence,
            });
        }
    }
    Ok(matching.map_or_else(
        || FundingPolicyDisposition::NotReported {
            symbol: request.symbol.clone(),
            request_started_us,
            received_at_us,
            source_revision: request.source_revision,
            source_fingerprint: request.source_fingerprint,
            sampler_generation: request.sampler_generation,
            request_sequence: request.request_sequence,
        },
        FundingPolicyDisposition::Reported,
    ))
}

/// Parses exactly one latest five-minute perpetual provider-basis row.
pub fn parse_provider_basis_response(
    body: &str,
    request: &ProviderBasisRequest,
    request_started_us: u64,
    received_at_us: u64,
) -> Result<ProviderBasisResponse, String> {
    validate_request_times(request_started_us, received_at_us)?;
    let rows = array(body)?;
    if rows.len() != 1 {
        return Err("provider basis must contain exactly one row".to_owned());
    }
    let row = &rows[0];
    let pair = text(row, "pair")?;
    let contract_type = text(row, "contractType")?;
    if pair != request.pair || contract_type != "PERPETUAL" {
        return Err("provider basis identity mismatch".to_owned());
    }
    let index_price = decimal(row, "indexPrice")?;
    let futures_price = decimal(row, "futuresPrice")?;
    let absolute_basis = decimal(row, "basis")?;
    let basis_rate = decimal(row, "basisRate")?;
    let annualized_basis_rate = optional_decimal(row, "annualizedBasisRate")?;
    if index_price <= 0.0
        || futures_price <= 0.0
        || !index_price.is_finite()
        || !futures_price.is_finite()
        || !absolute_basis.is_finite()
        || !basis_rate.is_finite()
        || annualized_basis_rate.is_some_and(|value| !value.is_finite())
    {
        return Err("invalid provider basis values".to_owned());
    }
    let period_start_us = millis_to_micros(integer(row, "timestamp")?)
        .map_err(|_| "provider basis timestamp overflows".to_owned())?;
    if period_start_us > received_at_us {
        return Err("provider basis period starts after receipt".to_owned());
    }
    Ok(ProviderBasisResponse {
        pair: pair.to_owned(),
        contract_type: contract_type.to_owned(),
        period: "5m".to_owned(),
        index_price,
        futures_price,
        absolute_basis,
        basis_rate,
        annualized_basis_rate,
        period_start_us,
        request_started_us,
        received_at_us,
        source_revision: request.source_revision,
        source_fingerprint: request.source_fingerprint,
        sampler_generation: request.sampler_generation,
        request_sequence: request.request_sequence,
    })
}

fn array(body: &str) -> Result<Vec<Value>, String> {
    serde_json::from_str::<Value>(body)
        .map_err(|error| format!("invalid sampled response JSON: {error}"))?
        .as_array()
        .cloned()
        .ok_or_else(|| "sampled response is not an array".to_owned())
}

fn text<'a>(row: &'a Value, key: &str) -> Result<&'a str, String> {
    row.get(key)
        .and_then(Value::as_str)
        .ok_or_else(|| format!("missing text field {key}"))
}

fn integer(row: &Value, key: &str) -> Result<u64, String> {
    row.get(key)
        .and_then(Value::as_u64)
        .ok_or_else(|| format!("missing integer field {key}"))
}

fn decimal(row: &Value, key: &str) -> Result<f64, String> {
    text(row, key)?
        .parse::<f64>()
        .map_err(|error| format!("invalid decimal field {key}: {error}"))
}

fn optional_decimal(row: &Value, key: &str) -> Result<Option<f64>, String> {
    let value = text(row, key)?;
    if value.is_empty() {
        Ok(None)
    } else {
        value
            .parse::<f64>()
            .map(Some)
            .map_err(|error| format!("invalid optional decimal field {key}: {error}"))
    }
}

fn validate_request_times(started_at_us: u64, received_at_us: u64) -> Result<(), String> {
    if received_at_us < started_at_us {
        Err("sample response precedes request".to_owned())
    } else {
        Ok(())
    }
}
