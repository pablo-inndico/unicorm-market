use std::collections::VecDeque;

use crate::{
    EvidenceAuthorityPolicy, EvidenceFamily, EvidenceFamilySnapshot, EvidenceLifecycle,
    EvidenceMetric, EvidenceQuality, LiquidationEvent, MeasurementUnit, OpenInterestSample,
    ReferencePriceEvent, ratio_to_bps, relative_change_bps,
};

/// Keeps derivative components independent so missing sampled inputs stay absent.
pub struct DerivativesPressureCalculator {
    capacity: usize,
    pub(crate) liquidation_window_us: u64,
    reference: Option<ReferencePriceEvent>,
    previous_interest: Option<OpenInterestSample>,
    interest: Option<OpenInterestSample>,
    pub(crate) liquidations: VecDeque<LiquidationEvent>,
}

impl DerivativesPressureCalculator {
    #[must_use]
    pub fn new(capacity: usize, liquidation_window_us: u64) -> Self {
        Self {
            capacity: capacity.max(1),
            liquidation_window_us: liquidation_window_us.max(1),
            reference: None,
            previous_interest: None,
            interest: None,
            liquidations: VecDeque::with_capacity(capacity.max(1)),
        }
    }

    pub fn observe_reference(&mut self, value: &ReferencePriceEvent) {
        if self
            .reference
            .as_ref()
            .is_none_or(|current| value.source.event_time_us >= current.source.event_time_us)
        {
            self.reference = Some(value.clone());
        }
    }

    pub fn observe_open_interest(&mut self, value: &OpenInterestSample) {
        if self
            .interest
            .as_ref()
            .is_some_and(|current| value.source.sequence <= current.source.sequence)
        {
            return;
        }
        self.previous_interest = self.interest.take();
        self.interest = Some(value.clone());
    }

    pub fn observe_liquidation(&mut self, value: &LiquidationEvent) {
        if self
            .liquidations
            .back()
            .is_some_and(|current| value.source.event_time_us < current.source.event_time_us)
        {
            return;
        }
        self.liquidations.push_back(value.clone());
        let cutoff = value
            .source
            .event_time_us
            .saturating_sub(self.liquidation_window_us);
        while self
            .liquidations
            .front()
            .is_some_and(|current| current.source.event_time_us < cutoff)
        {
            self.liquidations.pop_front();
        }
        while self.liquidations.len() > self.capacity {
            self.liquidations.pop_front();
        }
    }

    #[must_use]
    pub fn snapshot(
        &self,
        now_us: u64,
        reference_freshness_us: u64,
        interest_freshness_us: u64,
        liquidation_freshness_us: u64,
    ) -> (EvidenceFamilySnapshot, EvidenceFamilySnapshot) {
        (
            self.derivatives_snapshot(now_us, reference_freshness_us, interest_freshness_us),
            self.forced_snapshot(now_us, liquidation_freshness_us),
        )
    }

    fn derivatives_snapshot(
        &self,
        now_us: u64,
        reference_budget: u64,
        interest_budget: u64,
    ) -> EvidenceFamilySnapshot {
        if self.reference.is_none() && self.interest.is_none() {
            return EvidenceFamilySnapshot::unavailable(
                EvidenceFamily::DerivativesPressure,
                "mark/index/funding and sampled open interest unavailable",
            );
        }
        let reference_fresh = self
            .reference
            .as_ref()
            .is_some_and(|value| value.source.age_at(now_us) <= reference_budget);
        let interest_fresh = self.interest.as_ref().is_some_and(|value| {
            value.source.age_at(now_us) <= interest_budget && !value.rate_limited
        });
        let complete =
            self.reference.is_some() && self.previous_interest.is_some() && self.interest.is_some();
        let observation_span_us = self
            .previous_interest
            .as_ref()
            .zip(self.interest.as_ref())
            .map_or(0, |(previous, current)| {
                current
                    .source
                    .event_time_us
                    .saturating_sub(previous.source.event_time_us)
            });
        let sample_coverage_bps = self.interest.as_ref().map_or(0, |value| {
            value.observed_cadence_us.map_or(5_000, |observed| {
                if observed <= value.requested_cadence_us {
                    10_000
                } else {
                    (value.requested_cadence_us.saturating_mul(10_000) / observed.max(1))
                        .min(10_000)
                }
            })
        });
        let reference = self.reference.as_ref();
        let interest_change = self
            .previous_interest
            .as_ref()
            .zip(self.interest.as_ref())
            .and_then(|(previous, current)| {
                (previous.open_interest_base > 0.0 && interest_fresh)
                    .then(|| {
                        relative_change_bps(current.open_interest_base, previous.open_interest_base)
                            .ok()
                    })
                    .flatten()
            });
        let mark_index = reference
            .and_then(|value| {
                value
                    .index_price
                    .filter(|index| *index > 0.0)
                    .and_then(|index| relative_change_bps(value.mark_price, index).ok())
            })
            .filter(|_| reference_fresh);
        let event_time_us = self
            .interest
            .as_ref()
            .map(|v| v.source.event_time_us)
            .into_iter()
            .chain(reference.map(|v| v.source.event_time_us))
            .max()
            .unwrap_or(0);
        let receive_time_us = self
            .interest
            .as_ref()
            .map(|v| v.source.receive_time_us)
            .into_iter()
            .chain(reference.map(|v| v.source.receive_time_us))
            .max()
            .unwrap_or(0);
        let quality = EvidenceQuality {
            freshness_us: now_us.saturating_sub(receive_time_us),
            observation_span_us,
            temporal_coverage_bps: if complete { 10_000 } else { 5_000 },
            sample_coverage_bps,
            rank_coverage_bps: 10_000,
            sequence_continuous: self
                .interest
                .as_ref()
                .is_none_or(|value| !value.rate_limited),
            warmup_complete: complete,
            source_limited: self.interest.is_some(),
            ..EvidenceQuality::default()
        };
        let assessment = EvidenceAuthorityPolicy {
            freshness_budget_us: reference_budget.max(interest_budget),
            minimum_temporal_coverage_bps: 5_000,
            minimum_sample_coverage_bps: 5_000,
            minimum_rank_coverage_bps: 0,
            maximum_cross_source_skew_us: None,
        }
        .assess(quality);
        let authority = assessment.authority;
        EvidenceFamilySnapshot {
            family: EvidenceFamily::DerivativesPressure,
            lifecycle: EvidenceLifecycle::QualityVerified,
            authority,
            source: "futures-reference+sampled-open-interest".to_owned(),
            event_time_us,
            receive_time_us,
            freshness_us: now_us.saturating_sub(receive_time_us),
            coverage_bps: if complete { 10_000 } else { 5_000 },
            limitation: assessment.explain(
                "open interest is sampled and cannot identify which side opened a position",
            ),
            definition_version: "derivatives-pressure-v1".to_owned(),
            quality,
            metrics: vec![
                metric(
                    "mark_index_divergence_bps",
                    mark_index,
                    MeasurementUnit::BasisPoints,
                ),
                metric(
                    "funding_rate_bps",
                    reference
                        .and_then(|value| reference_fresh.then_some(value.funding_rate).flatten())
                        .and_then(|rate| ratio_to_bps(rate).ok()),
                    MeasurementUnit::BasisPoints,
                ),
                metric(
                    "open_interest_base",
                    self.interest
                        .as_ref()
                        .and_then(|value| interest_fresh.then_some(value.open_interest_base)),
                    MeasurementUnit::BaseQuantity,
                ),
                metric(
                    "open_interest_change_bps",
                    interest_change,
                    MeasurementUnit::BasisPoints,
                ),
                metric(
                    "open_interest_observed_cadence_us",
                    self.interest
                        .as_ref()
                        .and_then(|value| value.observed_cadence_us)
                        .map(|value| value as f64),
                    MeasurementUnit::Microseconds,
                ),
            ],
        }
    }
}

pub(crate) fn metric(name: &str, value: Option<f64>, unit: MeasurementUnit) -> EvidenceMetric {
    EvidenceMetric {
        name: name.to_owned(),
        value,
        unit,
    }
}
