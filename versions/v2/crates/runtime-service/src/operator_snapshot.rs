use std::sync::RwLock;

use v2_runtime_core::{
    INTERNAL_MEASUREMENT_SCHEMA_VERSION, MarketVisualSnapshot, OperatorSnapshot, QueueSnapshot,
    SettingsViewModel,
};

/// Publishes a complete observer snapshot after canonical state is released.
pub(crate) fn publish_operator_cache(published: &RwLock<OperatorSnapshot>, next: OperatorSnapshot) {
    if let Ok(mut current) = published.write() {
        *current = next;
    }
}

use crate::evidence_pipeline::EvidencePipelineStatus;
use crate::operator_snapshot_support::{
    context_readiness, empty_queue, futures_market_reason, market_reason, recording_reason,
    subscription_list, subscriptions, view_state_label,
};
use crate::{RuntimeState, now_us};

pub(crate) fn snapshot(
    state: &RuntimeState,
    market_visual: MarketVisualSnapshot,
    projection_drops: u64,
) -> OperatorSnapshot {
    snapshot_with_evidence(
        state,
        market_visual,
        projection_drops,
        EvidencePipelineStatus::unavailable(),
    )
}

pub(crate) fn snapshot_with_evidence(
    state: &RuntimeState,
    mut market_visual: MarketVisualSnapshot,
    projection_drops: u64,
    evidence: EvidencePipelineStatus,
) -> OperatorSnapshot {
    let accepted = state.settings.accepted_snapshot();
    let applied = state.runtime.applied_settings_snapshot();
    let view = SettingsViewModel::from_port(&state.settings);
    let coordinator = state.runtime.coordinator_snapshot();
    let market = state.runtime.market_snapshot();
    let context = state.runtime.context_snapshot();
    let displayed = applied.map_or(&state.staged, |snapshot| snapshot.candidate());
    let displayed_profile = displayed.operation_profile();
    let staged_change = accepted
        .as_ref()
        .is_none_or(|snapshot| snapshot.candidate() != &state.staged);
    let staged_context_change = accepted.as_ref().is_none_or(|snapshot| {
        snapshot.pair() != state.staged.pair()
            || snapshot.candidate().operation_horizon_us != state.staged.operation_horizon_us
    });
    let adapter = state.market_status.as_ref();
    let futures_market = state.futures_market_status.as_ref();
    let spot = state.spot_status.as_ref();
    let interest = state.open_interest_status.as_ref();
    let settings_state = view_state_label(view.state);
    let settings_sync_state = if staged_change {
        "PENDING APPLY"
    } else if accepted.as_ref().map(|value| value.fingerprint())
        != applied.map(|value| value.fingerprint())
    {
        "APPLYING"
    } else if state.settings.state() == v2_runtime_core::SessionState::Open {
        "PINNED / IN SYNC"
    } else {
        "IN SYNC"
    };
    let market_source = if !state.market_enabled {
        "disabled by operator".to_owned()
    } else {
        adapter.map_or_else(|| "not started".to_owned(), |status| status.source.clone())
    };
    let market_last_event_age_us = if state.runtime.market_last_event_us() == 0 {
        0
    } else {
        now_us().saturating_sub(state.runtime.market_last_event_us())
    };
    let market_reason = market_reason(state, market.validity);
    market_visual.source = market_source.clone();
    market_visual.source_age_us = market_last_event_age_us;
    market_visual.reason = if projection_drops == 0 {
        market_reason.clone()
    } else {
        format!("{market_reason} · visual bypass drops={projection_drops}")
    };
    let visible_bid_rows = market_visual.bids.len();
    let visible_ask_rows = market_visual.asks.len();
    let operator_schema_version = if state.staged.observation_policy.slice_c_policy_is_default()
        && displayed.observation_policy.slice_c_policy_is_default()
    {
        2
    } else {
        3
    };
    OperatorSnapshot {
        operator_schema_version,
        measurement_schema_version: INTERNAL_MEASUREMENT_SCHEMA_VERSION,
        session: state.settings.state(),
        settings_state: settings_state.to_owned(),
        settings_sync_state: settings_sync_state.to_owned(),
        pair: state.staged.pair().as_str().to_owned(),
        leverage: state.staged.leverage,
        applied_leverage: displayed.leverage,
        capital_quote: displayed.starting_capital_quote,
        operation_horizon_us: displayed_profile.policy.operation_horizon_us,
        fast_context_window_us: displayed_profile.policy.fast_window_us,
        slow_context_window_us: displayed_profile.policy.slow_window_us,
        context_policy_version: context.policy.version.to_owned(),
        context_readiness: if staged_context_change {
            "STAGED · apply to rebuild context".to_owned()
        } else {
            context_readiness(&context)
        },
        fast_coverage_bps: context.fast.coverage_bps,
        slow_coverage_bps: context.slow.coverage_bps,
        signal_life_us: context.signal_life_us,
        candidate_observations: context.candidate_observations,
        net_value_observations: context.net_value_observations,
        barrier_status: context.barrier_status.to_owned(),
        payoff_status: context.payoff_status.to_owned(),
        explicit_cost_bps: displayed_profile.explicit_cost_bps(),
        uncertainty_bps: displayed_profile.spread_uncertainty_bps,
        conservative_cost_bps: displayed_profile.conservative_cost_bps(),
        entry_fee_bps: displayed.entry_fee_bps,
        exit_fee_bps: displayed.exit_fee_bps,
        revision: accepted.as_ref().map(|value| value.revision()),
        fingerprint: accepted.as_ref().map(|value| value.fingerprint()),
        applied_revision: applied.map(|value| value.revision()),
        applied_fingerprint: applied.map(|value| value.fingerprint()),
        ticks: state.runtime.supervision().ticks,
        supervision_age_us: now_us().saturating_sub(state.runtime.supervision().last_tick_us),
        canonical_revision: coordinator.canonical_revision,
        ingress_lag_us: coordinator.ingress_lag_us,
        canonical_lag_us: coordinator.canonical_lag_us,
        publication_queue: coordinator.publication_queue,
        persistence_queue: coordinator.persistence_queue,
        diagnostics_queue: coordinator.diagnostics_queue,
        ingress_latency: coordinator.ingress_latency,
        canonical_latency: coordinator.canonical_latency,
        source_receive_latency: coordinator.source_receive_latency,
        canonical_processing_latency: coordinator.canonical_processing_latency,
        end_to_end_latency: coordinator.end_to_end_latency,
        deadline_misses: coordinator.deadline_misses,
        market_state: market.validity.to_string(),
        market_source,
        market_last_event_age_us,
        market_last_sequence: market.last_update_id,
        market_events: state.runtime.market_events(),
        market_gaps: market.gap_count,
        market_reason,
        market_source_generation: market.source_generation,
        market_first_update_id: market.first_update_id,
        market_previous_final_update_id: market.previous_final_update_id,
        canonical_depth_limit: market.canonical_depth_limit,
        retained_bid_levels: market.retained_bid_levels,
        retained_ask_levels: market.retained_ask_levels,
        bid_view_coverage_bps: market.bid_view_coverage_bps,
        ask_view_coverage_bps: market.ask_view_coverage_bps,
        market_checksum: market.checksum,
        instrument_grid_version: market.grid.schema_version,
        deep_refresh_required: market.deep_refresh_required,
        market_loss_boundaries: adapter.map_or(0, |value| value.loss_boundaries),
        market_recovery_age_us: adapter.map_or(0, |value| value.recovery_age_us),
        market_recovery_cause: adapter
            .and_then(|value| value.recovery_cause.clone())
            .unwrap_or_else(|| "none".to_owned()),
        context_cadence_us: context.cadence_us,
        context_expected_samples: context.expected_samples,
        context_observed_samples: context.observed_samples,
        context_missing_samples: context.missing_samples,
        context_late_samples: context.late_samples,
        context_last_tick_us: context.last_tick_us,
        futures_market_state: futures_market.map_or_else(
            || "UNAVAILABLE".to_owned(),
            |value| format!("{:?}", value.state).to_ascii_uppercase(),
        ),
        futures_market_source: futures_market
            .map_or_else(|| "not started".to_owned(), |value| value.source.clone()),
        futures_market_last_event_age_us: futures_market.map_or(0, |value| {
            if value.last_event_us > 0 {
                now_us().saturating_sub(value.last_event_us)
            } else {
                0
            }
        }),
        futures_market_events: futures_market.map_or(0, |value| value.received_events),
        futures_market_reason: futures_market_reason(futures_market),
        book_depth: format!("L{}", state.staged.book_depth.levels()),
        applied_pair: market.symbol,
        applied_book_depth: format!("L{}", market.depth.levels()),
        subscriptions: subscriptions(state),
        applied_subscriptions: subscription_list(displayed),
        funding_policy_sampler_enabled: state
            .staged
            .observation_policy
            .funding_policy_sampler_enabled,
        applied_funding_policy_sampler_enabled: displayed
            .observation_policy
            .funding_policy_sampler_enabled,
        provider_basis_sampler_enabled: state
            .staged
            .observation_policy
            .provider_basis_sampler_enabled,
        applied_provider_basis_sampler_enabled: displayed
            .observation_policy
            .provider_basis_sampler_enabled,
        funding_policy_poll_us: state.staged.observation_policy.funding_policy_poll_us,
        applied_funding_policy_poll_us: displayed.observation_policy.funding_policy_poll_us,
        funding_policy_stale_after_us: state
            .staged
            .observation_policy
            .funding_policy_stale_after_us,
        applied_funding_policy_stale_after_us: displayed
            .observation_policy
            .funding_policy_stale_after_us,
        provider_basis_poll_us: state.staged.observation_policy.provider_basis_poll_us,
        applied_provider_basis_poll_us: displayed.observation_policy.provider_basis_poll_us,
        provider_basis_stale_after_us: state
            .staged
            .observation_policy
            .provider_basis_stale_after_us,
        applied_provider_basis_stale_after_us: displayed
            .observation_policy
            .provider_basis_stale_after_us,
        market_visual,
        evidence: evidence.snapshot,
        evidence_queue: evidence.queue,
        evidence_processing: evidence.processing,
        evidence_processing_latency: evidence.processing_latency,
        spot_state: spot.map_or_else(
            || "UNAVAILABLE".to_owned(),
            |value| format!("{:?}", value.state).to_ascii_uppercase(),
        ),
        spot_source: spot.map_or_else(|| "not started".to_owned(), |value| value.source.clone()),
        spot_last_event_age_us: spot
            .map_or(0, |value| now_us().saturating_sub(value.last_event_us)),
        spot_events: spot.map_or(0, |value| value.received_events),
        spot_receive_latency: spot.map_or_else(Default::default, |value| value.receive_latency),
        open_interest_state: interest.map_or_else(
            || "UNAVAILABLE".to_owned(),
            |value| {
                if value.unavailable_reason.is_some() {
                    "DEGRADED".to_owned()
                } else {
                    "SAMPLING".to_owned()
                }
            },
        ),
        open_interest_samples: interest.map_or(0, |value| value.samples),
        open_interest_drops: interest.map_or(0, |value| value.drops),
        open_interest_rate_limits: interest.map_or(0, |value| value.rate_limits),
        open_interest_backoff_us: interest.map_or(0, |value| value.backoff_us),
        open_interest_reason: interest
            .and_then(|value| value.unavailable_reason.clone())
            .unwrap_or_else(|| "sampled source; not event-complete".to_owned()),
        open_interest_queue: interest.map_or_else(empty_queue, |value| QueueSnapshot {
            capacity: value.channel_capacity,
            depth: value.channel_depth,
            high_water_mark: value.channel_high_water,
            drops: value.drops,
            coalesced: 0,
            oldest_age_us: if value.last_sample_us == 0 {
                0
            } else {
                now_us().saturating_sub(value.last_sample_us)
            },
        }),
        open_interest_request_latency: interest
            .map_or_else(Default::default, |value| value.request_latency),
        recorder_queue: evidence.recorder.queue,
        recorder_segments: evidence.recorder.segments,
        recorder_records: evidence.recorder.records,
        recorder_incomplete_segments: evidence.recorder.incomplete_segments,
        recorder_lag_us: evidence.recorder.recorder_lag_us,
        recorder_latency: evidence.recorder.recorder_latency,
        recorder_reason: recording_reason(applied, evidence.recorder.last_error),
        recorder_capture_run_id: evidence.recorder.capture_run_id,
        recorder_active_segment_id: evidence.recorder.active_segment_id,
        recorder_manifest_complete: evidence.recorder.manifest_complete,
        visible_bid_rows,
        visible_ask_rows,
        futures_public_receive_latency: adapter
            .map_or_else(Default::default, |value| value.receive_latency),
        futures_market_receive_latency: futures_market
            .map_or_else(Default::default, |value| value.receive_latency),
        status: state.status.clone(),
        observation_appendix: None,
    }
}
