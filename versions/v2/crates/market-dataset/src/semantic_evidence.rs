use serde_json::Value;

use crate::{
    DatasetRecord,
    semantic_replay::{
        SemanticReplayError, required_bool, required_str, required_u64, semantic_error,
    },
};

pub(crate) fn validate_evidence(
    record: &DatasetRecord,
    payload: &Value,
    row: usize,
) -> Result<(), SemanticReplayError> {
    if required_u64(payload, "schema_version", row)? != 1
        || required_u64(payload, "measurement_schema_version", row)?
            != u64::from(record.measurement_schema_version)
        || required_str(payload, "evidence_set_version", row)? != record.feature_version
        || required_u64(payload, "source_revision", row)? != record.source_revision
        || required_u64(payload, "source_fingerprint", row)? != record.source_fingerprint
    {
        return Err(semantic_error(
            row,
            "evidence row identity disagrees with payload",
        ));
    }
    let families = payload
        .get("families")
        .and_then(Value::as_array)
        .ok_or_else(|| semantic_error(row, "evidence families are missing"))?;
    if families.len() != 6 {
        return Err(semantic_error(row, "evidence family count is not six"));
    }
    let expected = [
        "executed_flow",
        "liquidity_dynamics",
        "derivatives_pressure",
        "forced_flow",
        "spot_perpetual",
        "volatility_activity",
    ];
    for (family, expected_name) in families.iter().zip(expected) {
        validate_family(family, expected_name, row)?;
    }
    Ok(())
}

fn validate_family(
    family: &Value,
    expected_name: &str,
    row: usize,
) -> Result<(), SemanticReplayError> {
    if required_str(family, "family", row)? != expected_name {
        return Err(semantic_error(
            row,
            "evidence family identity or order is invalid",
        ));
    }
    let authority = required_str(family, "authority", row)?;
    if !matches!(
        authority,
        "authoritative" | "warming" | "partial" | "stale" | "disagreement" | "unavailable"
    ) {
        return Err(semantic_error(row, "unknown evidence authority"));
    }
    let lifecycle = required_str(family, "lifecycle", row)?;
    if !matches!(
        lifecycle,
        "proposed"
            | "collected"
            | "quality_verified"
            | "validated_for_research"
            | "rejected_redundant"
    ) {
        return Err(semantic_error(row, "unknown evidence lifecycle"));
    }
    required_str(family, "source", row)?;
    required_str(family, "limitation", row)?;
    required_str(family, "definition_version", row)?;
    required_u64(family, "event_time_us", row)?;
    required_u64(family, "receive_time_us", row)?;
    let freshness = required_u64(family, "freshness_us", row)?;
    if required_u64(family, "coverage_bps", row)? > 10_000 {
        return Err(semantic_error(row, "evidence coverage exceeds 10000 bps"));
    }
    validate_evidence_quality(family, freshness, row)?;
    validate_metrics(family, row)
}

fn validate_metrics(family: &Value, row: usize) -> Result<(), SemanticReplayError> {
    let metrics = family
        .get("metrics")
        .and_then(Value::as_array)
        .ok_or_else(|| semantic_error(row, "evidence metrics are missing"))?;
    for metric in metrics {
        required_str(metric, "name", row)?;
        required_str(metric, "unit", row)?;
        if metric
            .get("value")
            .is_none_or(|value| !(value.is_null() || value.is_number()))
        {
            return Err(semantic_error(row, "evidence metric value is invalid"));
        }
    }
    Ok(())
}

fn validate_evidence_quality(
    family: &Value,
    freshness: u64,
    row: usize,
) -> Result<(), SemanticReplayError> {
    let quality = family
        .get("quality")
        .ok_or_else(|| semantic_error(row, "evidence quality is missing"))?;
    required_u64(quality, "schema_version", row)?;
    if required_u64(quality, "freshness_us", row)? != freshness {
        return Err(semantic_error(row, "family and quality freshness disagree"));
    }
    required_u64(quality, "observation_span_us", row)?;
    for field in [
        "temporal_coverage_bps",
        "sample_coverage_bps",
        "rank_coverage_bps",
    ] {
        if required_u64(quality, field, row)? > 10_000 {
            return Err(semantic_error(
                row,
                format!("quality {field} exceeds 10000"),
            ));
        }
    }
    required_bool(quality, "sequence_continuous", row)?;
    required_bool(quality, "warmup_complete", row)?;
    required_bool(quality, "source_limited", row)?;
    required_u64(quality, "loss_count", row)?;
    match quality.get("cross_source_skew_us") {
        Some(value) if value.is_null() || value.as_u64().is_some() => Ok(()),
        _ => Err(semantic_error(row, "invalid cross-source skew")),
    }
}
