use serde_json::{Value, json};
use v2_runtime_core::{
    BookValidity, ContextFeatures, ContextSnapshot, ExactBookLevel, MarketObservationSnapshot,
    MarketStateSnapshot,
};

pub(crate) fn context_record_payload(observation: &MarketObservationSnapshot) -> Value {
    json!({
        "kind":"context_snapshot",
        "sampled_at_us":observation.observed_at_us,
        "fallback_price":fallback_price(observation),
        "input_market":market_state_payload(&observation.market),
        "output":context_output_payload(&observation.context),
    })
}

pub(crate) fn context_output_payload(snapshot: &ContextSnapshot) -> Value {
    json!({
        "policy":{
            "operation_horizon_us":snapshot.policy.operation_horizon_us,
            "fast_window_us":snapshot.policy.fast_window_us,
            "slow_window_us":snapshot.policy.slow_window_us,
            "decision_cadence_us":snapshot.policy.decision_cadence_us,
            "max_holding_us":snapshot.policy.max_holding_us,
            "warmup_us":snapshot.policy.warmup_us,
            "profile_expiry_us":snapshot.policy.profile_expiry_us,
            "timeout_policy":snapshot.policy.timeout_policy.as_str(),
            "version":snapshot.policy.version,
        },
        "signal_life_us":snapshot.signal_life_us,
        "candidate_observations":snapshot.candidate_observations,
        "net_value_observations":snapshot.net_value_observations,
        "barrier_status":snapshot.barrier_status,
        "payoff_status":snapshot.payoff_status,
        "explicit_cost_bps":snapshot.explicit_cost_bps,
        "uncertainty_bps":snapshot.uncertainty_bps,
        "conservative_cost_bps":snapshot.conservative_cost_bps,
        "cadence_us":snapshot.cadence_us,
        "last_sample_index":snapshot.last_sample_index,
        "last_tick_us":snapshot.last_tick_us,
        "expected_samples":snapshot.expected_samples,
        "observed_samples":snapshot.observed_samples,
        "missing_samples":snapshot.missing_samples,
        "late_samples":snapshot.late_samples,
        "latest_source_age_us":snapshot.latest_source_age_us,
        "source_revision":snapshot.source_revision,
        "source_fingerprint":snapshot.source_fingerprint,
        "fast":context_features_payload(&snapshot.fast),
        "slow":context_features_payload(&snapshot.slow),
    })
}

fn context_features_payload(value: &ContextFeatures) -> Value {
    json!({
        "window_us":value.window_us,
        "observations":value.observations,
        "expected_samples":value.expected_samples,
        "missing_samples":value.missing_samples,
        "sample_coverage_bps":value.sample_coverage_bps,
        "covered_duration_us":value.covered_duration_us,
        "latest_source_age_us":value.latest_source_age_us,
        "coverage_bps":value.coverage_bps,
        "ready":value.ready,
        "valid_book":value.valid_book,
        "mid_price":value.mid_price,
        "microprice":value.microprice,
        "spread_bps":value.spread_bps,
        "depth_imbalance":value.depth_imbalance,
        "realized_volatility_bps":value.realized_volatility_bps,
    })
}

fn market_state_payload(value: &MarketStateSnapshot) -> Value {
    json!({
        "symbol":value.symbol,
        "depth":value.depth.levels(),
        "validity":validity(value.validity),
        "source_generation":value.source_generation,
        "first_update_id":value.first_update_id,
        "last_update_id":value.last_update_id,
        "previous_final_update_id":value.previous_final_update_id,
        "last_exchange_time_us":value.last_exchange_time_us,
        "last_receive_time_us":value.last_receive_time_us,
        "bids":value.bids.iter().map(|level| json!([level.price,level.quantity])).collect::<Vec<_>>(),
        "asks":value.asks.iter().map(|level| json!([level.price,level.quantity])).collect::<Vec<_>>(),
        "exact_bids":exact_levels(&value.exact_bids),
        "exact_asks":exact_levels(&value.exact_asks),
        "retained_bid_levels":value.retained_bid_levels,
        "retained_ask_levels":value.retained_ask_levels,
        "requested_view_levels":value.requested_view_levels,
        "bid_view_coverage_bps":value.bid_view_coverage_bps,
        "ask_view_coverage_bps":value.ask_view_coverage_bps,
        "canonical_depth_limit":value.canonical_depth_limit,
        "canonical_policy_version":value.canonical_policy_version,
        "grid":{
            "version":value.grid.schema_version,"scale":value.grid.decimal_scale,
            "tick_units":value.grid.tick_size_units,"lot_units":value.grid.lot_size_units
        },
        "checksum":value.checksum,
        "gap_count":value.gap_count,
        "update_count":value.update_count,
        "loss_reason":value.loss_reason,
        "deep_refresh_required":value.deep_refresh_required,
    })
}

fn exact_levels(value: &[ExactBookLevel]) -> Vec<Value> {
    value
        .iter()
        .map(|level| json!([level.price.0, level.quantity.0]))
        .collect()
}

fn fallback_price(observation: &MarketObservationSnapshot) -> Option<f64> {
    observation
        .last_trade_price
        .or(observation.mark_price)
        .or_else(|| {
            match (
                observation.market.bids.first(),
                observation.market.asks.first(),
            ) {
                (Some(bid), Some(ask)) => Some((bid.price + ask.price) / 2.0),
                _ => None,
            }
        })
}

fn validity(value: BookValidity) -> &'static str {
    match value {
        BookValidity::Unavailable => "unavailable",
        BookValidity::Valid => "valid",
        BookValidity::Stale => "stale",
        BookValidity::GapDetected => "gap_detected",
    }
}
