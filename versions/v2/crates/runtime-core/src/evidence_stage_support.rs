use crate::{
    ContextSnapshot, EvidenceAuthority, EvidenceAuthorityPolicy, EvidenceFamily,
    EvidenceFamilySnapshot, EvidenceLifecycle, EvidenceMetric, EvidenceQuality,
    EvidenceReplayPolicy, MarketEvent, MeasurementUnit, SharedSettingsSnapshot,
};

pub(crate) fn evidence_policy_is_unchanged(
    current: &SharedSettingsSnapshot,
    next: &SharedSettingsSnapshot,
) -> bool {
    let current = current.candidate();
    let next = next.candidate();
    current.pair() == next.pair()
        && current.operation_horizon_us == next.operation_horizon_us
        && current.futures_freshness_us == next.futures_freshness_us
        && current.spot_freshness_us == next.spot_freshness_us
        && current.open_interest_freshness_us == next.open_interest_freshness_us
        && current.liquidation_freshness_us == next.liquidation_freshness_us
        && current.max_cross_source_skew_us == next.max_cross_source_skew_us
        && current.futures_evidence_subscriptions == next.futures_evidence_subscriptions
        && current.spot_evidence_subscriptions == next.spot_evidence_subscriptions
        && current.evidence_set_version == next.evidence_set_version
}

pub(crate) fn same_replay_calculation_policy(
    current: &EvidenceReplayPolicy,
    next: &EvidenceReplayPolicy,
) -> bool {
    current.market_pair == next.market_pair
        && current.evidence_set_version == next.evidence_set_version
        && current.window_us == next.window_us
        && current.futures_freshness_us == next.futures_freshness_us
        && current.spot_freshness_us == next.spot_freshness_us
        && current.interest_freshness_us == next.interest_freshness_us
        && current.liquidation_freshness_us == next.liquidation_freshness_us
        && current.max_cross_source_skew_us == next.max_cross_source_skew_us
}

pub(crate) fn context_family(
    now_us: u64,
    context: &ContextSnapshot,
    freshness_budget_us: u64,
) -> EvidenceFamilySnapshot {
    let available = context.fast.valid_book;
    let quality = EvidenceQuality {
        freshness_us: context.latest_source_age_us,
        observation_span_us: context.slow.covered_duration_us,
        temporal_coverage_bps: context.fast.coverage_bps.min(context.slow.coverage_bps),
        sample_coverage_bps: context
            .fast
            .sample_coverage_bps
            .min(context.slow.sample_coverage_bps),
        rank_coverage_bps: 10_000,
        sequence_continuous: context.fast.missing_samples == 0 && context.slow.missing_samples == 0,
        warmup_complete: context.fast.ready && context.slow.ready,
        ..EvidenceQuality::default()
    };
    let assessment = available.then(|| {
        EvidenceAuthorityPolicy {
            freshness_budget_us,
            minimum_temporal_coverage_bps: 9_000,
            minimum_sample_coverage_bps: 9_000,
            minimum_rank_coverage_bps: 0,
            maximum_cross_source_skew_us: None,
        }
        .assess(quality)
    });
    let authority = assessment.map_or(EvidenceAuthority::Unavailable, |value| value.authority);
    EvidenceFamilySnapshot {
        family: EvidenceFamily::VolatilityActivity,
        lifecycle: EvidenceLifecycle::QualityVerified,
        authority,
        source: "canonical-fast-slow-context".to_owned(),
        event_time_us: now_us,
        receive_time_us: now_us,
        freshness_us: quality.freshness_us,
        coverage_bps: context.fast.coverage_bps.min(context.slow.coverage_bps),
        limitation: assessment.map_or_else(
            || "canonical context book is unavailable".to_owned(),
            |value| value.explain("context conditions evidence and has no directional authority"),
        ),
        definition_version: "volatility-activity-context-v1".to_owned(),
        quality,
        metrics: vec![
            metric(
                "fast_realized_volatility_bps",
                context.fast.realized_volatility_bps,
                MeasurementUnit::BasisPoints,
            ),
            metric(
                "fast_depth_imbalance",
                context.fast.depth_imbalance,
                MeasurementUnit::Ratio,
            ),
            metric(
                "fast_observations",
                Some(context.fast.observations as f64),
                MeasurementUnit::Events,
            ),
            metric(
                "slow_observations",
                Some(context.slow.observations as f64),
                MeasurementUnit::Events,
            ),
        ],
    }
}

pub(crate) fn event_times(event: &MarketEvent) -> (u64, u64) {
    match event {
        MarketEvent::DepthSnapshot(value) => (value.exchange_time_us, value.received_time_us),
        MarketEvent::Depth(value) => (value.exchange_time_us, value.received_time_us),
        MarketEvent::Trade(value) => (value.exchange_time_us, value.received_time_us),
        MarketEvent::MarkPrice(value) => (value.exchange_time_us, value.received_time_us),
        MarketEvent::AggressorTrade(value) => source_times(&value.source),
        MarketEvent::ReferencePrice(value) => source_times(&value.source),
        MarketEvent::OpenInterest(value) => source_times(&value.source),
        MarketEvent::Liquidation(value) => source_times(&value.source),
        MarketEvent::SpotTrade(value) => source_times(&value.source),
        MarketEvent::SpotBook(value) => source_times(&value.source),
    }
}

fn source_times(source: &crate::SourceIdentity) -> (u64, u64) {
    (source.event_time_us, source.receive_time_us)
}

fn metric(name: &str, value: Option<f64>, unit: MeasurementUnit) -> EvidenceMetric {
    EvidenceMetric {
        name: name.to_owned(),
        value,
        unit,
    }
}
