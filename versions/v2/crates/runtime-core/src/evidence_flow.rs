use std::collections::VecDeque;

use crate::{
    AggressorSide, AggressorTradeEvent, EvidenceAuthorityPolicy, EvidenceFamily,
    EvidenceFamilySnapshot, EvidenceLifecycle, EvidenceMetric, EvidenceQuality, MeasurementUnit,
    coverage_bps, micros_to_seconds, rolling_loss::RollingLossCount,
};

/// Bounded incremental executed-flow calculator.
pub struct ExecutedFlowCalculator {
    window_us: u64,
    capacity: usize,
    trades: VecDeque<AggressorTradeEvent>,
    capacity_evictions: RollingLossCount,
}

impl ExecutedFlowCalculator {
    #[must_use]
    pub fn new(window_us: u64, capacity: usize) -> Self {
        Self {
            window_us: window_us.max(1),
            capacity: capacity.max(1),
            trades: VecDeque::with_capacity(capacity.max(1)),
            capacity_evictions: RollingLossCount::new(window_us),
        }
    }

    /// Opt-in closed resource version reserves the temporary push-before-evict slot.
    pub fn with_resource_policy(window_us: u64, policy: crate::EvidenceResourcePolicy) -> Self {
        let capacity = policy.executed_flow_capacity();
        if policy == crate::EvidenceResourcePolicy::LegacyV1 {
            return Self::new(window_us, capacity);
        }
        Self {
            window_us: window_us.max(1),
            capacity,
            trades: VecDeque::with_capacity(capacity + 1),
            capacity_evictions: RollingLossCount::new(window_us),
        }
    }
    /// Actual ring allocation in event slots, including the bounded overflow reserve.
    pub fn allocated_event_capacity(&self) -> usize {
        self.trades.capacity()
    }

    pub fn observe(&mut self, trade: &AggressorTradeEvent) {
        if self.trades.back().is_some_and(|last| {
            trade.source.event_time_us < last.source.event_time_us
                || (trade.source.event_time_us == last.source.event_time_us
                    && trade.source.sequence <= last.source.sequence)
        }) {
            return;
        }
        self.trades.push_back(trade.clone());
        let cutoff = trade.source.event_time_us.saturating_sub(self.window_us);
        while self
            .trades
            .front()
            .is_some_and(|value| value.source.event_time_us < cutoff)
        {
            self.trades.pop_front();
        }
        while self.trades.len() > self.capacity {
            self.trades.pop_front();
            self.capacity_evictions.observe(trade.source.event_time_us);
        }
    }

    #[must_use]
    pub fn retained_events(&self) -> usize {
        self.trades.len()
    }

    #[must_use]
    pub fn snapshot(&self, now_us: u64, freshness_budget_us: u64) -> EvidenceFamilySnapshot {
        let Some(last) = self.trades.back() else {
            return EvidenceFamilySnapshot::unavailable(
                EvidenceFamily::ExecutedFlow,
                "no futures aggressor trades",
            );
        };
        let freshness = last.source.age_at(now_us);
        let stale = freshness > freshness_budget_us;
        let mut buy_quote = 0.0;
        let mut sell_quote = 0.0;
        let mut maximum = 0.0_f64;
        let mut signed_events = 0.0;
        for trade in &self.trades {
            let quote = trade.quote_notional();
            maximum = maximum.max(quote);
            match trade.side {
                AggressorSide::Buy => {
                    buy_quote += quote;
                    signed_events += 1.0;
                }
                AggressorSide::Sell => {
                    sell_quote += quote;
                    signed_events -= 1.0;
                }
            }
        }
        let total = buy_quote + sell_quote;
        let elapsed_us = self.trades.front().map_or(1, |first| {
            last.source
                .event_time_us
                .saturating_sub(first.source.event_time_us)
                .max(1)
        });
        let elapsed_secs = micros_to_seconds(elapsed_us);
        let temporal_coverage_bps = coverage_bps(elapsed_us, self.window_us)
            .expect("executed-flow window must be non-zero");
        let capacity_evictions = self.capacity_evictions.count_at(now_us);
        let expected_events = (self.trades.len() as u64).saturating_add(capacity_evictions);
        let sample_coverage_bps = coverage_bps(self.trades.len() as u64, expected_events.max(1))
            .expect("executed-flow event count is positive");
        let quality = EvidenceQuality {
            freshness_us: freshness,
            observation_span_us: elapsed_us,
            temporal_coverage_bps,
            sample_coverage_bps,
            rank_coverage_bps: 10_000,
            sequence_continuous: true,
            warmup_complete: temporal_coverage_bps >= 9_000 && sample_coverage_bps >= 9_000,
            source_limited: capacity_evictions > 0,
            ..EvidenceQuality::default()
        };
        let assessment = EvidenceAuthorityPolicy {
            freshness_budget_us,
            minimum_temporal_coverage_bps: 9_000,
            minimum_sample_coverage_bps: 9_000,
            minimum_rank_coverage_bps: 0,
            maximum_cross_source_skew_us: None,
        }
        .assess(quality);
        let authority = assessment.authority;
        let value = |number| if stale { None } else { Some(number) };
        EvidenceFamilySnapshot {
            family: EvidenceFamily::ExecutedFlow,
            lifecycle: EvidenceLifecycle::QualityVerified,
            authority,
            source: "futures-aggressor-trade".to_owned(),
            event_time_us: last.source.event_time_us,
            receive_time_us: last.source.receive_time_us,
            freshness_us: freshness,
            coverage_bps: temporal_coverage_bps,
            limitation: assessment.explain(&if capacity_evictions > 0 {
                format!(
                    "aggregate trades identify aggressor side, not participant identity; {capacity_evictions} in-window events exceeded bounded retention"
                )
            } else {
                "aggregate trades identify aggressor side, not participant identity".to_owned()
            }),
            definition_version: "executed-flow-v1".to_owned(),
            quality,
            metrics: vec![
                metric(
                    "signed_quote_notional",
                    value(buy_quote - sell_quote),
                    MeasurementUnit::QuoteAmount,
                ),
                metric(
                    "buy_sell_imbalance",
                    value(if total > 0.0 {
                        (buy_quote - sell_quote) / total
                    } else {
                        0.0
                    }),
                    MeasurementUnit::Ratio,
                ),
                metric(
                    "event_intensity",
                    value(self.trades.len() as f64 / elapsed_secs),
                    MeasurementUnit::EventsPerSecond,
                ),
                metric(
                    "volume_intensity",
                    value(total / elapsed_secs),
                    MeasurementUnit::QuotePerSecond,
                ),
                metric(
                    "size_concentration",
                    value(if total > 0.0 { maximum / total } else { 0.0 }),
                    MeasurementUnit::Ratio,
                ),
                metric(
                    "side_persistence",
                    value(signed_events / self.trades.len() as f64),
                    MeasurementUnit::Ratio,
                ),
            ],
        }
    }
}

fn metric(name: &str, value: Option<f64>, unit: MeasurementUnit) -> EvidenceMetric {
    EvidenceMetric {
        name: name.to_owned(),
        value,
        unit,
    }
}
