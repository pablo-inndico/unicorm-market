use serde_json::Value;
use v2_runtime_core::{
    CONTEXT_POLICY_VERSION, ContextAggregator, ContextFeatures, ContextSnapshot,
    ContextWindowPolicy, OperationProfile, TimeoutPolicy,
};

use crate::{
    DatasetRecord,
    context_payload::context_output_payload,
    semantic_compare::{first_difference, semantically_equal},
    semantic_context_market::decode_market_state,
    semantic_replay::{
        SemanticReplayError, optional_f64, optional_u64, required_bool, required_f64, required_str,
        required_u64, semantic_error,
    },
};

pub(crate) struct ReplayContextOwner {
    pair: String,
    aggregator: ContextAggregator,
}

pub(crate) fn recompute_context(
    record: &DatasetRecord,
    payload: &Value,
    owner: &mut Option<ReplayContextOwner>,
    row: usize,
) -> Result<ContextSnapshot, SemanticReplayError> {
    let output = payload
        .get("output")
        .ok_or_else(|| semantic_error(row, "context output is missing"))?;
    let expected = decode_context_snapshot(output, row)?;
    if expected.source_revision != record.source_revision
        || expected.source_fingerprint != record.source_fingerprint
    {
        return Err(semantic_error(row, "context provenance disagrees with row"));
    }
    let profile = OperationProfile::from_policy(
        expected.policy,
        expected.explicit_cost_bps,
        0.0,
        expected.uncertainty_bps,
    );
    let market = decode_market_state(
        payload
            .get("input_market")
            .ok_or_else(|| semantic_error(row, "context market input is missing"))?,
        row,
    )?;
    if owner
        .as_ref()
        .is_none_or(|current| current.pair != market.symbol)
    {
        *owner = Some(ReplayContextOwner {
            pair: market.symbol.clone(),
            aggregator: ContextAggregator::new(expected.policy, profile),
        });
    }
    let owner = owner
        .as_mut()
        .ok_or_else(|| semantic_error(row, "context replay owner unavailable"))?;
    owner
        .aggregator
        .apply_replay_profile(expected.policy, profile);
    let sampled_at_us = required_u64(payload, "sampled_at_us", row)?;
    let fallback_price = optional_f64(payload, "fallback_price", row)?;
    let mut actual = owner
        .aggregator
        .sample_at(sampled_at_us, &market, fallback_price);
    actual.source_revision = record.source_revision;
    actual.source_fingerprint = record.source_fingerprint;
    let actual_payload = context_output_payload(&actual);
    if !semantically_equal(output, &actual_payload) {
        return Err(semantic_error(
            row,
            format!(
                "recomputed context disagrees with persisted output at {}",
                first_difference(output, &actual_payload, "$.output")
            ),
        ));
    }
    Ok(actual)
}

pub(crate) fn decode_context_snapshot(
    value: &Value,
    row: usize,
) -> Result<ContextSnapshot, SemanticReplayError> {
    let policy = decode_policy(
        value
            .get("policy")
            .ok_or_else(|| semantic_error(row, "context policy is missing"))?,
        row,
    )?;
    if required_str(value, "barrier_status", row)? != "UNAVAILABLE"
        || required_str(value, "payoff_status", row)? != "UNAVAILABLE"
    {
        return Err(semantic_error(row, "unsupported context authority"));
    }
    Ok(ContextSnapshot {
        policy,
        fast: decode_features(value, "fast", row)?,
        slow: decode_features(value, "slow", row)?,
        signal_life_us: required_u64(value, "signal_life_us", row)?,
        candidate_observations: required_u64(value, "candidate_observations", row)?,
        net_value_observations: required_u64(value, "net_value_observations", row)?,
        barrier_status: "UNAVAILABLE",
        payoff_status: "UNAVAILABLE",
        explicit_cost_bps: required_f64(value, "explicit_cost_bps", row)?,
        uncertainty_bps: required_f64(value, "uncertainty_bps", row)?,
        conservative_cost_bps: required_f64(value, "conservative_cost_bps", row)?,
        cadence_us: required_u64(value, "cadence_us", row)?,
        last_sample_index: optional_u64(value, "last_sample_index", row)?,
        last_tick_us: required_u64(value, "last_tick_us", row)?,
        expected_samples: required_u64(value, "expected_samples", row)?,
        observed_samples: required_u64(value, "observed_samples", row)?,
        missing_samples: required_u64(value, "missing_samples", row)?,
        late_samples: required_u64(value, "late_samples", row)?,
        latest_source_age_us: required_u64(value, "latest_source_age_us", row)?,
        source_revision: required_u64(value, "source_revision", row)?,
        source_fingerprint: required_u64(value, "source_fingerprint", row)?,
    })
}

fn decode_policy(value: &Value, row: usize) -> Result<ContextWindowPolicy, SemanticReplayError> {
    if required_str(value, "version", row)? != CONTEXT_POLICY_VERSION
        || required_str(value, "timeout_policy", row)? != "close-at-max-holding"
    {
        return Err(semantic_error(row, "unsupported context policy version"));
    }
    Ok(ContextWindowPolicy {
        operation_horizon_us: required_u64(value, "operation_horizon_us", row)?,
        fast_window_us: required_u64(value, "fast_window_us", row)?,
        slow_window_us: required_u64(value, "slow_window_us", row)?,
        decision_cadence_us: required_u64(value, "decision_cadence_us", row)?,
        max_holding_us: required_u64(value, "max_holding_us", row)?,
        warmup_us: required_u64(value, "warmup_us", row)?,
        profile_expiry_us: required_u64(value, "profile_expiry_us", row)?,
        timeout_policy: TimeoutPolicy::CloseAtMaxHolding,
        version: CONTEXT_POLICY_VERSION,
    })
}

fn decode_features(
    value: &Value,
    name: &str,
    row: usize,
) -> Result<ContextFeatures, SemanticReplayError> {
    let value = value
        .get(name)
        .ok_or_else(|| semantic_error(row, format!("missing {name} context")))?;
    Ok(ContextFeatures {
        window_us: required_u64(value, "window_us", row)?,
        observations: required_u64(value, "observations", row)?,
        expected_samples: required_u64(value, "expected_samples", row)?,
        missing_samples: required_u64(value, "missing_samples", row)?,
        sample_coverage_bps: coverage(value, "sample_coverage_bps", row)?,
        covered_duration_us: required_u64(value, "covered_duration_us", row)?,
        latest_source_age_us: required_u64(value, "latest_source_age_us", row)?,
        coverage_bps: coverage(value, "coverage_bps", row)?,
        ready: required_bool(value, "ready", row)?,
        valid_book: required_bool(value, "valid_book", row)?,
        mid_price: optional_f64(value, "mid_price", row)?,
        microprice: optional_f64(value, "microprice", row)?,
        spread_bps: optional_f64(value, "spread_bps", row)?,
        depth_imbalance: optional_f64(value, "depth_imbalance", row)?,
        realized_volatility_bps: optional_f64(value, "realized_volatility_bps", row)?,
    })
}

fn coverage(value: &Value, name: &str, row: usize) -> Result<u64, SemanticReplayError> {
    let result = required_u64(value, name, row)?;
    (result <= 10_000)
        .then_some(result)
        .ok_or_else(|| semantic_error(row, format!("{name} exceeds 10000")))
}
