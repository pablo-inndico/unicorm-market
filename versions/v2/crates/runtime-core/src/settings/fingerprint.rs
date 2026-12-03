use crate::CONTEXT_POLICY_VERSION;

use super::SettingsCandidate;

pub(super) const V7_HASH_ALGORITHM: &str = "fnv1a64-v1";
pub(super) const V8_HASH_ALGORITHM: &str = "fnv1a64-v1";

pub(super) fn legacy_v6(candidate: &SettingsCandidate) -> u64 {
    let rendered = format!("{candidate:?}");
    let marker = ", observation_policy: ";
    let policy_start = rendered
        .rfind(marker)
        .expect("observation policy remains the final Settings field");
    let legacy = format!("{} }}", &rendered[..policy_start]);
    fnv1a64(format!("{CONTEXT_POLICY_VERSION}|{legacy}").as_bytes())
}

pub(super) fn canonical_v7(candidate: &SettingsCandidate) -> u64 {
    fnv1a64(canonical_v7_bytes(candidate).as_bytes())
}

pub(super) fn canonical_v8(candidate: &SettingsCandidate) -> u64 {
    fnv1a64(canonical_v8_bytes(candidate).as_bytes())
}

pub(super) fn canonical_v9(candidate: &SettingsCandidate) -> u64 {
    let mut canonical = canonical_v8_bytes(candidate).replacen("settings-v8", "settings-v9", 1);
    for field in super::positioning::fields(candidate) {
        canonical.push('|');
        canonical.push_str(&field);
    }
    fnv1a64(canonical.as_bytes())
}

pub(crate) fn canonical_v8_bytes(candidate: &SettingsCandidate) -> String {
    let mut canonical = canonical_v7_bytes(candidate).replacen("settings-v7", "settings-v8", 1);
    for field in slice_c_policy_fields(candidate) {
        canonical.push('|');
        canonical.push_str(&field);
    }
    canonical
}

pub(crate) fn canonical_v7_bytes(candidate: &SettingsCandidate) -> String {
    let subscriptions = join_codes(candidate.subscriptions.iter().map(|value| *value as u8));
    let futures = join_codes(
        candidate
            .futures_evidence_subscriptions
            .iter()
            .map(|value| *value as u8),
    );
    let spot = join_codes(
        candidate
            .spot_evidence_subscriptions
            .iter()
            .map(|value| *value as u8),
    );
    let mut fields = vec![
        "settings-v7".to_owned(),
        V7_HASH_ALGORITHM.to_owned(),
        CONTEXT_POLICY_VERSION.to_owned(),
        candidate.pair().as_str().to_owned(),
        (candidate.venue as u8).to_string(),
        (candidate.market_type as u8).to_string(),
        (candidate.execution_mode as u8).to_string(),
        candidate.starting_capital_quote.to_string(),
        (candidate.margin_mode as u8).to_string(),
        candidate.leverage.to_string(),
        candidate.max_notional_quote.to_string(),
        candidate.max_concurrent_positions.to_string(),
        candidate.operation_horizon_us.to_string(),
        candidate.per_trade_loss_fraction.to_string(),
        candidate.max_exposure_fraction.to_string(),
        candidate.entry_fee_bps.to_string(),
        candidate.exit_fee_bps.to_string(),
        candidate.max_spread_bps.to_string(),
        candidate.minimum_expected_utility_bps.to_string(),
        (candidate.kill_switch as u8).to_string(),
        subscriptions,
        candidate.book_depth.levels().to_string(),
        candidate.stale_after_us.to_string(),
        (candidate.missing_data_policy as u8).to_string(),
        (candidate.disagreement_policy as u8).to_string(),
        (candidate.book_gap_policy as u8).to_string(),
        candidate.reconnect_limit.to_string(),
        candidate.recovery_backoff_us.to_string(),
        futures,
        spot,
        candidate.open_interest_poll_us.to_string(),
        candidate.futures_freshness_us.to_string(),
        candidate.spot_freshness_us.to_string(),
        candidate.open_interest_freshness_us.to_string(),
        candidate.liquidation_freshness_us.to_string(),
        candidate.max_cross_source_skew_us.to_string(),
        candidate.evidence_set_version.clone(),
        u8::from(candidate.dataset_policy.enabled).to_string(),
        candidate.dataset_policy.queue_capacity.to_string(),
        candidate.dataset_policy.segment_rows.to_string(),
        candidate.dataset_policy.retention_segments.to_string(),
    ];
    fields.extend(policy_fields(candidate));
    fields.join("|")
}

pub(super) fn policy_fields(candidate: &SettingsCandidate) -> Vec<String> {
    let policy = &candidate.observation_policy;
    [
        policy.executed_trade_bridge,
        policy.rpi_depth_source,
        policy.reference_price_bridge,
        policy.forced_liquidation_bridge,
        policy.current_open_interest_bridge,
        policy.historical_open_interest_sampler,
        policy.global_account_ratio_sampler,
        policy.top_trader_account_ratio_sampler,
        policy.top_trader_position_ratio_sampler,
        policy.companion_recording_enabled,
        policy.operator_appendix_enabled,
    ]
    .into_iter()
    .map(|value| u8::from(value).to_string())
    .chain(
        [
            policy.high_rate_queue_capacity,
            policy.depth_queue_capacity,
            policy.reference_queue_capacity,
            policy.liquidation_queue_capacity,
            policy.sampled_queue_capacity,
            policy.loss_lineage_capacity,
            policy.max_operator_appendix_bytes,
        ]
        .into_iter()
        .map(|value| value.to_string()),
    )
    .collect()
}

pub(super) fn slice_c_policy_fields(candidate: &SettingsCandidate) -> [String; 6] {
    let policy = &candidate.observation_policy;
    [
        u8::from(policy.funding_policy_sampler_enabled).to_string(),
        u8::from(policy.provider_basis_sampler_enabled).to_string(),
        policy.funding_policy_poll_us.to_string(),
        policy.funding_policy_stale_after_us.to_string(),
        policy.provider_basis_poll_us.to_string(),
        policy.provider_basis_stale_after_us.to_string(),
    ]
}

fn join_codes(values: impl Iterator<Item = u8>) -> String {
    values
        .map(|value| value.to_string())
        .collect::<Vec<_>>()
        .join(",")
}

pub(super) fn fnv1a64(bytes: &[u8]) -> u64 {
    bytes.iter().fold(1_469_598_103_934_665_603, |hash, byte| {
        (hash ^ u64::from(*byte)).wrapping_mul(1_099_511_628_211)
    })
}
