use crate::{
    BasisPoints, DurationMicros, EvidenceSnapshot, GlobalAccountPolicyEdit,
    GlobalAccountPolicyView, LatencyDistribution, LatencySummary, LeverageMultiple,
    MarketVisualSnapshot, QueueSnapshot, QuoteAmount, SessionState,
};

/// Commands accepted by an operator client. The runtime remains authoritative.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum OperatorCommand {
    CyclePair,
    AdjustLeverage(f64),
    Apply,
    Open,
    Close,
    CycleBookDepth,
    ToggleDepthSubscription,
    ToggleMarketData,
    ToggleFundingPolicySampler,
    ToggleProviderBasisSampler,
    CycleFundingPolicyPoll,
    CycleFundingPolicyStale,
    CycleProviderBasisPoll,
    CycleProviderBasisStale,
    /// Stage base/companion recording OFF; runtime validates CLOSED and Apply.
    DisableDatasetRecording,
    /// Edit only the staged global-account policy; backend validates CLOSED.
    EditGlobalAccountPolicy(GlobalAccountPolicyEdit),
    EditTopAccountPolicy(crate::TopAccountPolicyEdit),
    EditTopPositionPolicy(crate::TopPositionPolicyEdit),
    /// Stage one existing observation flag; runtime validates CLOSED and support.
    ToggleObservationSource(crate::ObservationSwitch),
}

/// Human-rate state published by the headless runtime to operator surfaces.
#[derive(Clone, Debug, PartialEq)]
pub struct OperatorSnapshot {
    pub operator_schema_version: u32,
    pub measurement_schema_version: u32,
    pub session: SessionState,
    pub settings_state: String,
    /// Full-candidate relation between editable, persisted, and runtime state.
    pub settings_sync_state: String,
    pub pair: String,
    pub leverage: LeverageMultiple,
    pub applied_leverage: LeverageMultiple,
    pub capital_quote: QuoteAmount,
    pub operation_horizon_us: DurationMicros,
    pub fast_context_window_us: DurationMicros,
    pub slow_context_window_us: DurationMicros,
    pub context_policy_version: String,
    pub context_readiness: String,
    pub fast_coverage_bps: u64,
    pub slow_coverage_bps: u64,
    pub signal_life_us: DurationMicros,
    pub candidate_observations: u64,
    pub net_value_observations: u64,
    pub barrier_status: String,
    pub payoff_status: String,
    pub explicit_cost_bps: BasisPoints,
    pub uncertainty_bps: BasisPoints,
    pub conservative_cost_bps: BasisPoints,
    pub entry_fee_bps: BasisPoints,
    pub exit_fee_bps: BasisPoints,
    pub revision: Option<u64>,
    pub fingerprint: Option<u64>,
    pub applied_revision: Option<u64>,
    pub applied_fingerprint: Option<u64>,
    pub ticks: u64,
    pub supervision_age_us: u64,
    pub canonical_revision: u64,
    /// Legacy scalar retained for transport compatibility.
    pub ingress_lag_us: u64,
    /// Legacy scalar retained for transport compatibility.
    pub canonical_lag_us: u64,
    pub publication_queue: QueueSnapshot,
    pub persistence_queue: QueueSnapshot,
    pub diagnostics_queue: QueueSnapshot,
    /// Legacy summary retained for transport compatibility.
    pub ingress_latency: LatencySummary,
    /// Legacy summary retained for transport compatibility.
    pub canonical_latency: LatencySummary,
    pub source_receive_latency: LatencyDistribution,
    pub canonical_processing_latency: LatencyDistribution,
    pub end_to_end_latency: LatencyDistribution,
    pub deadline_misses: u64,
    pub market_state: String,
    pub market_source: String,
    pub market_last_event_age_us: u64,
    pub market_last_sequence: u64,
    pub market_events: u64,
    pub market_gaps: u64,
    pub market_reason: String,
    pub market_source_generation: u64,
    pub market_first_update_id: u64,
    pub market_previous_final_update_id: Option<u64>,
    pub canonical_depth_limit: usize,
    pub retained_bid_levels: usize,
    pub retained_ask_levels: usize,
    pub bid_view_coverage_bps: u16,
    pub ask_view_coverage_bps: u16,
    pub market_checksum: u64,
    pub instrument_grid_version: u16,
    pub deep_refresh_required: bool,
    pub market_loss_boundaries: u64,
    pub market_recovery_age_us: u64,
    pub market_recovery_cause: String,
    pub context_cadence_us: u64,
    pub context_expected_samples: u64,
    pub context_observed_samples: u64,
    pub context_missing_samples: u64,
    pub context_late_samples: u64,
    pub context_last_tick_us: u64,
    pub futures_market_state: String,
    pub futures_market_source: String,
    pub futures_market_last_event_age_us: u64,
    pub futures_market_events: u64,
    pub futures_market_reason: String,
    /// Candidate row count currently selected for the operator book view.
    pub book_depth: String,
    /// Pair currently owned by the canonical market runtime.
    pub applied_pair: String,
    /// Row count currently applied to the operator book view.
    pub applied_book_depth: String,
    pub subscriptions: String,
    pub applied_subscriptions: String,
    pub funding_policy_sampler_enabled: bool,
    pub applied_funding_policy_sampler_enabled: bool,
    pub provider_basis_sampler_enabled: bool,
    pub applied_provider_basis_sampler_enabled: bool,
    pub funding_policy_poll_us: DurationMicros,
    pub applied_funding_policy_poll_us: DurationMicros,
    pub funding_policy_stale_after_us: DurationMicros,
    pub applied_funding_policy_stale_after_us: DurationMicros,
    pub provider_basis_poll_us: DurationMicros,
    pub applied_provider_basis_poll_us: DurationMicros,
    pub provider_basis_stale_after_us: DurationMicros,
    pub applied_provider_basis_stale_after_us: DurationMicros,
    pub market_visual: MarketVisualSnapshot,
    pub evidence: EvidenceSnapshot,
    pub evidence_queue: QueueSnapshot,
    pub evidence_processing: LatencySummary,
    pub evidence_processing_latency: LatencyDistribution,
    pub spot_state: String,
    pub spot_source: String,
    pub spot_last_event_age_us: u64,
    pub spot_events: u64,
    pub spot_receive_latency: LatencyDistribution,
    pub open_interest_state: String,
    pub open_interest_samples: u64,
    pub open_interest_drops: u64,
    pub open_interest_rate_limits: u64,
    pub open_interest_backoff_us: u64,
    pub open_interest_reason: String,
    pub open_interest_queue: QueueSnapshot,
    pub open_interest_request_latency: LatencyDistribution,
    pub recorder_queue: QueueSnapshot,
    pub recorder_segments: u64,
    pub recorder_records: u64,
    pub recorder_incomplete_segments: u64,
    pub recorder_lag_us: u64,
    pub recorder_latency: LatencyDistribution,
    pub recorder_reason: String,
    pub recorder_capture_run_id: String,
    pub recorder_active_segment_id: u64,
    pub recorder_manifest_complete: bool,
    pub visible_bid_rows: usize,
    pub visible_ask_rows: usize,
    pub futures_public_receive_latency: LatencyDistribution,
    pub futures_market_receive_latency: LatencyDistribution,
    pub status: String,
    /// Optional delimiter-safe observation payload framed by the service.
    pub observation_appendix: Option<String>,
}

/// Transport boundary used by the TUI. It is deliberately independent of UI.
pub trait OperatorPort {
    fn snapshot(&mut self) -> Result<OperatorSnapshot, String>;
    /// Optional OC1 external presentation read; old implementations remain valid.
    fn observation_controls(&mut self) -> Result<crate::ObservationControlsView, String> {
        Err("observation controls read is unsupported".into())
    }
    /// Optional external policy read; old implementations remain compatible.
    fn global_account_policy(&mut self) -> Result<GlobalAccountPolicyView, String> {
        Err("global-account settings read is unsupported".to_owned())
    }
    /// Optional separate F2 read projection; never internal configuration.
    fn top_account_policy(&mut self) -> Result<crate::TopAccountPolicyView, String> {
        Err("top-account settings read is unsupported".into())
    }
    fn top_position_policy(&mut self) -> Result<crate::TopPositionPolicyView, String> {
        Err("top-position settings read is unsupported".into())
    }
    fn execute(&mut self, command: OperatorCommand) -> Result<OperatorSnapshot, String>;
}
