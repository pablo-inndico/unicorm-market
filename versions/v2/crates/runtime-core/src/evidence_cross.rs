use crate::{
    EvidenceAuthorityPolicy, EvidenceFamily, EvidenceFamilySnapshot, EvidenceLifecycle,
    EvidenceMetric, EvidenceQuality, MeasurementUnit, PriceQuotePerBase, SourceIdentity,
    relative_change_bps,
};

/// Latest-common-time spot/perpetual alignment calculator.
pub struct CrossMarketCalculator {
    max_skew_us: u64,
    futures: Option<(PriceQuotePerBase, SourceIdentity)>,
    spot: Option<(PriceQuotePerBase, SourceIdentity)>,
}

impl CrossMarketCalculator {
    #[must_use]
    pub fn new(max_skew_us: u64) -> Self {
        Self {
            max_skew_us,
            futures: None,
            spot: None,
        }
    }

    pub fn observe_futures(&mut self, price: PriceQuotePerBase, source: SourceIdentity) {
        if self
            .futures
            .as_ref()
            .is_none_or(|(_, current)| source.event_time_us >= current.event_time_us)
        {
            self.futures = Some((price, source));
        }
    }

    pub fn observe_spot(&mut self, price: PriceQuotePerBase, source: SourceIdentity) {
        if self
            .spot
            .as_ref()
            .is_none_or(|(_, current)| source.event_time_us >= current.event_time_us)
        {
            self.spot = Some((price, source));
        }
    }

    #[must_use]
    pub fn snapshot(&self, now_us: u64, freshness_budget_us: u64) -> EvidenceFamilySnapshot {
        let (Some((futures_price, futures)), Some((spot_price, spot))) =
            (&self.futures, &self.spot)
        else {
            return EvidenceFamilySnapshot::unavailable(
                EvidenceFamily::SpotPerpetual,
                "both spot and futures are required",
            );
        };
        let skew = futures.event_time_us.abs_diff(spot.event_time_us);
        let event_time_us = futures.event_time_us.min(spot.event_time_us);
        let receive_time_us = futures.receive_time_us.max(spot.receive_time_us);
        let freshness = now_us.saturating_sub(receive_time_us);
        let aligned = skew <= self.max_skew_us;
        let fresh = freshness <= freshness_budget_us;
        let quality = EvidenceQuality {
            freshness_us: freshness,
            observation_span_us: 0,
            temporal_coverage_bps: 10_000,
            sample_coverage_bps: 10_000,
            rank_coverage_bps: 10_000,
            sequence_continuous: true,
            cross_source_skew_us: Some(skew),
            warmup_complete: true,
            ..EvidenceQuality::default()
        };
        let assessment = EvidenceAuthorityPolicy {
            freshness_budget_us,
            minimum_temporal_coverage_bps: 0,
            minimum_sample_coverage_bps: 0,
            minimum_rank_coverage_bps: 0,
            maximum_cross_source_skew_us: Some(self.max_skew_us),
        }
        .assess(quality);
        let authority = assessment.authority;
        let usable = aligned && fresh;
        let divergence = relative_change_bps(*futures_price, *spot_price).ok();
        EvidenceFamilySnapshot {
            family: EvidenceFamily::SpotPerpetual,
            lifecycle: EvidenceLifecycle::QualityVerified,
            authority,
            source: "spot+futures".to_owned(),
            event_time_us,
            receive_time_us,
            freshness_us: freshness,
            coverage_bps: if aligned { 10_000 } else { 0 },
            limitation: assessment.explain(&if !aligned {
                format!("join skew {skew}us exceeds {}us budget", self.max_skew_us)
            } else {
                "single-venue spot/perpetual confirmation; no cross-exchange authority".to_owned()
            }),
            definition_version: "spot-perpetual-v1".to_owned(),
            quality,
            metrics: vec![
                metric(
                    "divergence_bps",
                    usable.then_some(divergence).flatten(),
                    MeasurementUnit::BasisPoints,
                ),
                metric(
                    "join_skew_us",
                    Some(skew as f64),
                    MeasurementUnit::Microseconds,
                ),
                metric(
                    "latest_common_time_us",
                    Some(event_time_us as f64),
                    MeasurementUnit::UnixMicroseconds,
                ),
                metric(
                    "lead_lag_us",
                    usable.then_some(futures.event_time_us as f64 - spot.event_time_us as f64),
                    MeasurementUnit::Microseconds,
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
