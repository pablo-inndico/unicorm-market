use crate::{
    AggressorSide, DerivativesPressureCalculator, EvidenceAuthorityPolicy, EvidenceFamily,
    EvidenceFamilySnapshot, EvidenceLifecycle, EvidenceQuality, MeasurementUnit,
    evidence_derivatives::metric,
};

impl DerivativesPressureCalculator {
    pub(crate) fn forced_snapshot(
        &self,
        now_us: u64,
        freshness_budget_us: u64,
    ) -> EvidenceFamilySnapshot {
        let Some(last) = self.liquidations.back() else {
            return EvidenceFamilySnapshot::unavailable(
                EvidenceFamily::ForcedFlow,
                "partial public liquidation stream unavailable",
            );
        };
        let freshness = last.source.age_at(now_us);
        let fresh = freshness <= freshness_budget_us;
        let mut buy = 0.0;
        let mut sell = 0.0;
        for event in &self.liquidations {
            let quote = event.price * event.filled_quantity;
            match event.side {
                AggressorSide::Buy => buy += quote,
                AggressorSide::Sell => sell += quote,
            }
        }
        let observation_span_us = self.liquidations.front().map_or(0, |first| {
            last.source
                .event_time_us
                .saturating_sub(first.source.event_time_us)
        });
        let temporal_coverage_bps =
            crate::coverage_bps(observation_span_us, self.liquidation_window_us)
                .expect("liquidation window must be positive");
        let quality = EvidenceQuality {
            freshness_us: freshness,
            observation_span_us,
            temporal_coverage_bps,
            sample_coverage_bps: 0,
            rank_coverage_bps: 10_000,
            sequence_continuous: true,
            warmup_complete: true,
            source_limited: true,
            ..EvidenceQuality::default()
        };
        let assessment = EvidenceAuthorityPolicy {
            freshness_budget_us,
            minimum_temporal_coverage_bps: 0,
            minimum_sample_coverage_bps: 0,
            minimum_rank_coverage_bps: 0,
            maximum_cross_source_skew_us: None,
        }
        .assess(quality);
        let authority = assessment.authority;
        EvidenceFamilySnapshot {
            family: EvidenceFamily::ForcedFlow,
            lifecycle: EvidenceLifecycle::QualityVerified,
            authority,
            source: "futures-forced-order-snapshot".to_owned(),
            event_time_us: last.source.event_time_us,
            receive_time_us: last.source.receive_time_us,
            freshness_us: freshness,
            coverage_bps: 0,
            limitation: assessment.explain(
                "public liquidation snapshots are partial and never total liquidation volume",
            ),
            definition_version: "forced-flow-v1".to_owned(),
            quality,
            metrics: vec![
                metric(
                    "observed_buy_liquidation_quote",
                    fresh.then_some(buy),
                    MeasurementUnit::QuoteAmount,
                ),
                metric(
                    "observed_sell_liquidation_quote",
                    fresh.then_some(sell),
                    MeasurementUnit::QuoteAmount,
                ),
                metric(
                    "observed_snapshot_count",
                    fresh.then_some(self.liquidations.len() as f64),
                    MeasurementUnit::Snapshots,
                ),
            ],
        }
    }
}
