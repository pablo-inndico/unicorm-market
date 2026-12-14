use std::collections::VecDeque;

use crate::{
    BookValidity, EvidenceAuthorityPolicy, EvidenceFamily, EvidenceFamilySnapshot,
    EvidenceLifecycle, EvidenceQuality, MarketStateSnapshot, MeasurementUnit,
    evidence_derivatives::metric,
    evidence_liquidity_change::{rank_coverage, side_change},
    rolling_loss::RollingLossCount,
};

/// Incremental multi-level depth-change evidence over the canonical book.
pub struct LiquidityDynamicsCalculator {
    levels: usize,
    previous: Option<MarketStateSnapshot>,
    latest: Option<LiquidityPoint>,
    window_us: u64,
    observation_times: VecDeque<u64>,
    capacity: usize,
    capacity_evictions: RollingLossCount,
}

struct LiquidityPoint {
    event_time_us: u64,
    receive_time_us: u64,
    source_revision: u64,
    source_fingerprint: u64,
    bid_change_quote: f64,
    ask_change_quote: f64,
    additions_quote: f64,
    reductions_quote: f64,
    depletion_quote: f64,
    replenishment_quote: f64,
    observation_span_us: u64,
    rank_coverage_bps: u64,
    sequence_continuous: bool,
}

impl LiquidityDynamicsCalculator {
    #[must_use]
    pub fn new(levels: usize) -> Self {
        Self {
            levels: levels.max(1),
            previous: None,
            latest: None,
            window_us: 120_000_000,
            observation_times: VecDeque::with_capacity(4_096),
            capacity: 4_096,
            capacity_evictions: RollingLossCount::new(120_000_000),
        }
    }

    #[must_use]
    pub fn with_window(levels: usize, window_us: u64) -> Self {
        let mut value = Self::new(levels);
        value.window_us = window_us.max(1);
        value.capacity_evictions = RollingLossCount::new(value.window_us);
        value
    }

    pub fn observe(
        &mut self,
        book: &MarketStateSnapshot,
        event_time_us: u64,
        receive_time_us: u64,
        source_revision: u64,
        source_fingerprint: u64,
    ) {
        if self
            .previous
            .as_ref()
            .is_some_and(|previous| book.source_generation != previous.source_generation)
        {
            self.previous = None;
            self.latest = None;
            self.observation_times.clear();
            self.capacity_evictions = RollingLossCount::new(self.window_us);
        }
        if self
            .previous
            .as_ref()
            .is_some_and(|previous| book.last_update_id <= previous.last_update_id)
        {
            return;
        }
        let cutoff = event_time_us.saturating_sub(self.window_us);
        while self
            .observation_times
            .front()
            .is_some_and(|time| *time < cutoff)
        {
            self.observation_times.pop_front();
        }
        self.observation_times.push_back(event_time_us);
        while self.observation_times.len() > self.capacity {
            self.observation_times.pop_front();
            self.capacity_evictions.observe(event_time_us);
        }
        let observation_span_us = self
            .observation_times
            .front()
            .map_or(0, |first| event_time_us.saturating_sub(*first));
        if let Some(previous) = &self.previous {
            let bid = side_change(
                &previous.exact_bids,
                &book.exact_bids,
                self.levels,
                book.grid,
            );
            let ask = side_change(
                &previous.exact_asks,
                &book.exact_asks,
                self.levels,
                book.grid,
            );
            self.latest = Some(LiquidityPoint {
                event_time_us,
                receive_time_us,
                source_revision,
                source_fingerprint,
                bid_change_quote: bid.net,
                ask_change_quote: ask.net,
                additions_quote: bid.additions + ask.additions,
                reductions_quote: bid.reductions + ask.reductions,
                depletion_quote: bid.best_reduction + ask.best_reduction,
                replenishment_quote: bid.best_addition + ask.best_addition,
                observation_span_us,
                rank_coverage_bps: u64::from(rank_coverage(
                    book.retained_bid_levels.min(book.retained_ask_levels),
                    self.levels,
                )),
                sequence_continuous: book.validity == BookValidity::Valid,
            });
        }
        self.previous = Some(book.clone());
    }

    #[must_use]
    pub fn snapshot(&self, now_us: u64, freshness_budget_us: u64) -> EvidenceFamilySnapshot {
        let Some(point) = &self.latest else {
            return EvidenceFamilySnapshot::unavailable(
                EvidenceFamily::LiquidityDynamics,
                "two sequence-valid book states are required",
            );
        };
        let freshness = now_us.saturating_sub(point.receive_time_us);
        let temporal_coverage_bps = crate::coverage_bps(point.observation_span_us, self.window_us)
            .expect("liquidity window must be positive");
        let capacity_evictions = self.capacity_evictions.count_at(now_us);
        let expected_samples =
            (self.observation_times.len() as u64).saturating_add(capacity_evictions);
        let sample_coverage_bps =
            crate::coverage_bps(self.observation_times.len() as u64, expected_samples.max(1))
                .expect("liquidity observation count is positive");
        let quality = EvidenceQuality {
            freshness_us: freshness,
            observation_span_us: point.observation_span_us,
            temporal_coverage_bps,
            sample_coverage_bps,
            rank_coverage_bps: point.rank_coverage_bps,
            sequence_continuous: point.sequence_continuous,
            warmup_complete: temporal_coverage_bps >= 9_000
                && sample_coverage_bps >= 9_000
                && self.observation_times.len() >= 2,
            source_limited: capacity_evictions > 0,
            ..EvidenceQuality::default()
        };
        let assessment = EvidenceAuthorityPolicy {
            freshness_budget_us,
            minimum_temporal_coverage_bps: 9_000,
            minimum_sample_coverage_bps: 9_000,
            minimum_rank_coverage_bps: 9_000,
            maximum_cross_source_skew_us: None,
        }
        .assess(quality);
        let authority = assessment.authority;
        let usable = !matches!(
            authority,
            crate::EvidenceAuthority::Stale | crate::EvidenceAuthority::Unavailable
        );
        let value = |number| usable.then_some(number);
        EvidenceFamilySnapshot {
            family: EvidenceFamily::LiquidityDynamics,
            lifecycle: EvidenceLifecycle::QualityVerified,
            authority,
            source: format!(
                "canonical-futures-book:r{}:{:016x}",
                point.source_revision, point.source_fingerprint
            ),
            event_time_us: point.event_time_us,
            receive_time_us: point.receive_time_us,
            freshness_us: freshness,
            coverage_bps: temporal_coverage_bps.min(point.rank_coverage_bps),
            limitation: assessment.explain(
                "public depth reductions cannot identify cancellation versus execution cause",
            ),
            definition_version: "liquidity-dynamics-v1".to_owned(),
            quality,
            metrics: vec![
                metric(
                    "multi_level_ofi_quote",
                    value(point.bid_change_quote - point.ask_change_quote),
                    MeasurementUnit::QuoteAmount,
                ),
                metric(
                    "bid_depth_change_quote",
                    value(point.bid_change_quote),
                    MeasurementUnit::QuoteAmount,
                ),
                metric(
                    "ask_depth_change_quote",
                    value(point.ask_change_quote),
                    MeasurementUnit::QuoteAmount,
                ),
                metric(
                    "depth_addition_quote",
                    value(point.additions_quote),
                    MeasurementUnit::QuoteAmount,
                ),
                metric(
                    "depth_reduction_quote",
                    value(point.reductions_quote),
                    MeasurementUnit::QuoteAmount,
                ),
                metric(
                    "depletion_quote",
                    value(point.depletion_quote),
                    MeasurementUnit::QuoteAmount,
                ),
                metric(
                    "replenishment_quote",
                    value(point.replenishment_quote),
                    MeasurementUnit::QuoteAmount,
                ),
                metric(
                    "cause_uncertainty",
                    value(if point.reductions_quote > 0.0 {
                        1.0
                    } else {
                        0.0
                    }),
                    MeasurementUnit::Ratio,
                ),
            ],
        }
    }
}
