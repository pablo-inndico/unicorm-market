//! Pure fixed-size F3 read methods; no I/O, clock access or arithmetic recomputation.
use super::*;

impl TopTraderPositionState {
    /// One fixed-size snapshot; expired samples stay diagnostic, not authoritative.
    /// Clock regressions expose unavailable ages rather than inventing timestamps.
    pub fn snapshot(&self, now_us: u64) -> Option<TopTraderPositionObservationSnapshot> {
        if !self.enabled() {
            return None;
        }
        let provider_age_us = self
            .latest
            .and_then(|v| now_us.checked_sub(v.details.period_end_us));
        let receipt_age_us = self
            .latest
            .and_then(|v| now_us.checked_sub(v.header.sample.receive_time_us));
        let mut limitations = self
            .latest
            .map_or(LimitationSet::default(), |v| v.header.limitations);
        for code in self
            .request_limitations
            .iter()
            .chain(self.source_limitations.iter())
        {
            limitations.insert(code);
        }
        let mut availability = if self.latest.is_some() {
            A::Authoritative
        } else {
            A::Warming
        };
        if !limitations.is_empty() {
            availability = A::Partial;
        }
        if provider_age_us.is_some_and(|age| {
            age > self
                .settings
                .candidate()
                .observation_policy
                .top_trader_position_ratio_stale_after_us
        }) {
            limitations.insert(L::StaleInput);
            availability = A::Stale;
        }
        if self.latest.is_none() {
            limitations.insert(L::SourceUnavailable);
            availability = if self
                .quality
                .is_none_or(|q| matches!(q.details.kind, K::Starting | K::Healthy))
            {
                A::Warming
            } else {
                A::Unavailable
            };
        }
        if !self.request_limitations.is_empty()
            || !self.source_limitations.is_empty() && self.latest.is_some()
        {
            availability = A::Unavailable;
        }
        if self.access_refusal.is_some() {
            limitations.insert(L::CredentialUnavailable);
            limitations.insert(L::SourceUnavailable);
            availability = A::Unavailable;
        }
        if self.regressed {
            limitations.insert(L::NotComparablePeriod);
            availability = A::Unavailable;
        }
        if self.unknown > 0 {
            limitations.insert(L::AdmissionLoss);
            availability = A::Unavailable;
        }
        if self.overflow {
            limitations.insert(L::ArithmeticOverflow);
            availability = A::Unavailable;
        }
        if now_us < self.last_admission {
            limitations.insert(L::SourceUnavailable);
            availability = A::Unavailable;
        }
        Some(TopTraderPositionObservationSnapshot {
            schema_version: 1,
            settings_revision: self.settings.revision(),
            settings_fingerprint: self.settings.fingerprint(),
            source_generation: self.generation,
            assessed_at_us: now_us,
            latest: self.latest,
            quality: self.quality,
            access_refusal: self.access_refusal,
            request_watermark: self.request,
            reported_receipts: self.receipts,
            distinct_periods: self.periods,
            unknown_lineage_overflows: self.unknown,
            provider_age_us,
            receipt_age_us,
            quality_age_us: self
                .quality
                .and_then(|q| now_us.checked_sub(q.details.assessed_at_us)),
            availability,
            limitations,
        })
    }
    pub(super) fn enabled(&self) -> bool {
        self.settings
            .candidate()
            .observation_policy
            .top_trader_position_ratio_sampler
    }
    /// Qualified descriptive change from this same full Settings authority.
    pub fn change_snapshot(&self, now_us: u64) -> Option<ChangeSnapshot> {
        self.snapshot_pair(now_us).map(|(_, change)| change)
    }
    /// One raw assessment and its cached, operationally qualified change.
    pub fn snapshot_pair(
        &self,
        now_us: u64,
    ) -> Option<(TopTraderPositionObservationSnapshot, ChangeSnapshot)> {
        let raw = self.snapshot(now_us)?;
        Some((
            raw,
            qualify(self.series.snapshot(now_us), &raw, self.applications),
        ))
    }
}
