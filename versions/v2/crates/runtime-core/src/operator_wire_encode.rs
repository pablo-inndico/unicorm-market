use crate::{
    LatencySummary, OperatorSnapshot, QueueSnapshot,
    evidence_wire::encode_evidence,
    operator_wire::{FIELD_COUNT, OPERATOR_V2_FIELD_COUNT},
    operator_wire_market::push_market_visual,
    operator_wire_values::{clean, push_distribution, session},
};

/// Encodes the complete operator read model for the local Unix-socket adapter.
#[must_use]
pub fn encode_operator_snapshot(snapshot: &OperatorSnapshot) -> String {
    let mut fields = vec![
        session(snapshot.session).to_owned(),
        clean(&snapshot.settings_state),
        clean(&snapshot.pair),
        snapshot.leverage.to_string(),
        snapshot.capital_quote.to_string(),
        snapshot.operation_horizon_us.to_string(),
        snapshot.fast_context_window_us.to_string(),
        snapshot.slow_context_window_us.to_string(),
        clean(&snapshot.context_policy_version),
        clean(&snapshot.context_readiness),
        snapshot.fast_coverage_bps.to_string(),
        snapshot.slow_coverage_bps.to_string(),
        snapshot.signal_life_us.to_string(),
        snapshot.candidate_observations.to_string(),
        snapshot.net_value_observations.to_string(),
        clean(&snapshot.barrier_status),
        clean(&snapshot.payoff_status),
        snapshot.explicit_cost_bps.to_string(),
        snapshot.uncertainty_bps.to_string(),
        snapshot.conservative_cost_bps.to_string(),
        snapshot.entry_fee_bps.to_string(),
        snapshot.exit_fee_bps.to_string(),
        snapshot.revision.unwrap_or_default().to_string(),
        snapshot.fingerprint.unwrap_or_default().to_string(),
        snapshot.ticks.to_string(),
        snapshot.supervision_age_us.to_string(),
        clean(&snapshot.status),
        snapshot.canonical_revision.to_string(),
        snapshot.ingress_lag_us.to_string(),
        snapshot.canonical_lag_us.to_string(),
    ];
    push_queue(&mut fields, snapshot.publication_queue);
    push_queue(&mut fields, snapshot.persistence_queue);
    push_queue(&mut fields, snapshot.diagnostics_queue);
    push_latency(&mut fields, snapshot.ingress_latency);
    push_latency(&mut fields, snapshot.canonical_latency);
    fields.extend([
        snapshot.deadline_misses.to_string(),
        clean(&snapshot.market_state),
        clean(&snapshot.market_source),
        snapshot.market_last_event_age_us.to_string(),
        snapshot.market_last_sequence.to_string(),
        snapshot.market_events.to_string(),
        snapshot.market_gaps.to_string(),
        clean(&snapshot.market_reason),
        clean(&snapshot.book_depth),
        clean(&snapshot.applied_pair),
        clean(&snapshot.applied_book_depth),
        clean(&snapshot.subscriptions),
    ]);
    push_market_visual(&mut fields, &snapshot.market_visual);
    fields.extend([
        clean(&snapshot.settings_sync_state),
        snapshot.applied_leverage.to_string(),
        snapshot.applied_revision.unwrap_or_default().to_string(),
        snapshot.applied_fingerprint.unwrap_or_default().to_string(),
        clean(&snapshot.applied_subscriptions),
        encode_evidence(&snapshot.evidence),
    ]);
    push_queue(&mut fields, snapshot.evidence_queue);
    push_latency(&mut fields, snapshot.evidence_processing);
    fields.extend([
        clean(&snapshot.spot_state),
        clean(&snapshot.spot_source),
        snapshot.spot_last_event_age_us.to_string(),
        snapshot.spot_events.to_string(),
        clean(&snapshot.open_interest_state),
        snapshot.open_interest_samples.to_string(),
        snapshot.open_interest_drops.to_string(),
        snapshot.open_interest_rate_limits.to_string(),
        snapshot.open_interest_backoff_us.to_string(),
        clean(&snapshot.open_interest_reason),
    ]);
    push_queue(&mut fields, snapshot.open_interest_queue);
    push_queue(&mut fields, snapshot.recorder_queue);
    fields.extend([
        snapshot.recorder_segments.to_string(),
        snapshot.recorder_records.to_string(),
        snapshot.recorder_incomplete_segments.to_string(),
        snapshot.recorder_lag_us.to_string(),
        clean(&snapshot.recorder_reason),
        clean(&snapshot.futures_market_state),
        clean(&snapshot.futures_market_source),
        snapshot.futures_market_last_event_age_us.to_string(),
        snapshot.futures_market_events.to_string(),
        clean(&snapshot.futures_market_reason),
    ]);
    for distribution in [
        snapshot.source_receive_latency,
        snapshot.canonical_processing_latency,
        snapshot.end_to_end_latency,
        snapshot.futures_public_receive_latency,
        snapshot.futures_market_receive_latency,
        snapshot.spot_receive_latency,
        snapshot.open_interest_request_latency,
        snapshot.evidence_processing_latency,
        snapshot.recorder_latency,
    ] {
        push_distribution(&mut fields, distribution);
    }
    fields.push(snapshot.measurement_schema_version.to_string());
    fields.extend([
        if snapshot.operator_schema_version >= 3 {
            "3".to_owned()
        } else {
            "2".to_owned()
        },
        snapshot.market_source_generation.to_string(),
        snapshot.market_first_update_id.to_string(),
        snapshot
            .market_previous_final_update_id
            .unwrap_or_default()
            .to_string(),
        snapshot.canonical_depth_limit.to_string(),
        snapshot.retained_bid_levels.to_string(),
        snapshot.retained_ask_levels.to_string(),
        snapshot.bid_view_coverage_bps.to_string(),
        snapshot.ask_view_coverage_bps.to_string(),
        snapshot.market_checksum.to_string(),
        snapshot.instrument_grid_version.to_string(),
        snapshot.market_loss_boundaries.to_string(),
        snapshot.market_recovery_age_us.to_string(),
        clean(&snapshot.market_recovery_cause),
        snapshot.context_cadence_us.to_string(),
        snapshot.context_expected_samples.to_string(),
        snapshot.context_observed_samples.to_string(),
        snapshot.context_missing_samples.to_string(),
        snapshot.context_late_samples.to_string(),
        snapshot.context_last_tick_us.to_string(),
        clean(&snapshot.recorder_capture_run_id),
        snapshot.recorder_active_segment_id.to_string(),
        u8::from(snapshot.recorder_manifest_complete).to_string(),
        snapshot.visible_bid_rows.to_string(),
        snapshot.visible_ask_rows.to_string(),
        u8::from(snapshot.deep_refresh_required).to_string(),
    ]);
    if snapshot.operator_schema_version >= 3 {
        fields.extend([
            u8::from(snapshot.funding_policy_sampler_enabled).to_string(),
            u8::from(snapshot.applied_funding_policy_sampler_enabled).to_string(),
            u8::from(snapshot.provider_basis_sampler_enabled).to_string(),
            u8::from(snapshot.applied_provider_basis_sampler_enabled).to_string(),
            snapshot.funding_policy_poll_us.to_string(),
            snapshot.applied_funding_policy_poll_us.to_string(),
            snapshot.funding_policy_stale_after_us.to_string(),
            snapshot.applied_funding_policy_stale_after_us.to_string(),
            snapshot.provider_basis_poll_us.to_string(),
            snapshot.applied_provider_basis_poll_us.to_string(),
            snapshot.provider_basis_stale_after_us.to_string(),
            snapshot.applied_provider_basis_stale_after_us.to_string(),
        ]);
    }
    let expected_fields = if snapshot.operator_schema_version >= 3 {
        FIELD_COUNT
    } else {
        OPERATOR_V2_FIELD_COUNT
    };
    debug_assert_eq!(fields.len() + 1, expected_fields);
    if let Some(appendix) = snapshot
        .observation_appendix
        .as_ref()
        .filter(|value| crate::operator_wire_values::validate_observation_appendix(value).is_ok())
    {
        fields.push(appendix.clone());
    }
    format!("SNAP|{}", fields.join("|"))
}

fn push_queue(fields: &mut Vec<String>, value: QueueSnapshot) {
    fields.extend([
        value.capacity.to_string(),
        value.depth.to_string(),
        value.high_water_mark.to_string(),
        value.drops.to_string(),
        value.coalesced.to_string(),
        value.oldest_age_us.to_string(),
    ]);
}

fn push_latency(fields: &mut Vec<String>, value: LatencySummary) {
    fields.extend([
        value.p50_us.to_string(),
        value.p95_us.to_string(),
        value.p99_us.to_string(),
        value.max_us.to_string(),
    ]);
}
