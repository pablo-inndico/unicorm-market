//! Constant-space pure F1 owner. No exchange, storage, clocks or polling.
use super::{
    change_qualification::{QualifiedGlobalAccountChangeSnapshot as ChangeSnapshot, qualify},
    quality::GlobalAccountQualityKind as K,
    snapshot::{GlobalAccountFact, GlobalAccountObservationSnapshot, GlobalAccountQualityFact},
};
use crate::{
    LimitationCode as L, LimitationSet, ObservationAvailability as A, ObservationPayload,
    TypedObservation,
};
use std::sync::Arc;
use v2_runtime_core::SharedSettingsSnapshot;

/// One independently disableable F1 owner retaining the full applied allocation.
/// Provider receipt and assessment ordinals are deliberately independent.
pub struct GlobalAccountState {
    settings: SharedSettingsSnapshot,
    series: super::change::GlobalAccountSeries,
    generation: u64,
    request: u64,
    assessment: u64,
    source_assessment: u64,
    last_admission: u64,
    applications: Option<u64>,
    latest: Option<GlobalAccountFact>,
    quality: Option<GlobalAccountQualityFact>,
    receipts: u64,
    periods: u64,
    unknown: u64,
    request_limitations: LimitationSet,
    source_limitations: LimitationSet,
    regressed: bool,
    overflow: bool,
}
impl GlobalAccountState {
    /// Construction does not start a source or silently upgrade legacy policy.
    pub fn new(settings: SharedSettingsSnapshot) -> Self {
        Self {
            series: super::change::GlobalAccountSeries::new(settings.clone()),
            settings,
            generation: 0,
            request: 0,
            assessment: 0,
            source_assessment: 0,
            last_admission: 0,
            applications: Some(0),
            latest: None,
            quality: None,
            receipts: 0,
            periods: 0,
            unknown: 0,
            request_limitations: LimitationSet::default(),
            source_limitations: LimitationSet::default(),
            regressed: false,
            overflow: false,
        }
    }
    /// Same complete immutable object supplied at construction.
    pub fn settings_snapshot(&self) -> &SharedSettingsSnapshot {
        &self.settings
    }

    /// Invalid, foreign, duplicate fact or retired-generation input is unchanged.
    /// True means a valid receipt was processed, not that a value is authoritative.
    pub fn apply(
        &mut self,
        observation: TypedObservation,
        settings: &SharedSettingsSnapshot,
        admitted_at_us: u64,
    ) -> bool {
        let source = observation.header.sample.source;
        let supported = match observation.payload {
            ObservationPayload::GlobalAccountRatioDetails(v) => {
                self.settings.schema_version() >= 9 && v.matches_header(&observation.header)
            }
            ObservationPayload::GlobalAccountQuality(v) => {
                (self.settings.schema_version() >= 9 || v.kind == K::PolicyUpgradeRequired)
                    && v.matches_header(&observation.header)
            }
            _ => false,
        };
        if !self.enabled()
            || !Arc::ptr_eq(settings, &self.settings)
            || !supported
            || source.settings_revision != self.settings.revision()
            || source.settings_fingerprint != self.settings.fingerprint()
            || source.pair.as_str() != self.settings.candidate().pair().as_str()
            || source.source_generation < self.generation
            || admitted_at_us < observation.header.sample.receive_time_us
            || admitted_at_us < self.last_admission
        {
            return false;
        }
        if source.source_generation == self.generation
            && matches!(observation.payload, ObservationPayload::GlobalAccountRatioDetails(v) if v.request_sequence <= self.request)
        {
            return false;
        }
        if source.source_generation > self.generation {
            *self = Self::new(self.settings.clone());
            self.generation = source.source_generation;
        }
        self.last_admission = admitted_at_us;
        self.applications = self.applications.and_then(|n| n.checked_add(1));
        if self.applications.is_none() {
            self.overflow = true;
            return true;
        }
        match observation.payload {
            ObservationPayload::GlobalAccountRatioDetails(details) => {
                self.request = details.request_sequence;
                self.receipts = self.receipts.checked_add(1).unwrap_or_else(|| {
                    self.overflow = true;
                    u64::MAX
                });
                let fact = GlobalAccountFact {
                    header: observation.header,
                    details,
                };
                let disposition = self.series.apply(fact, settings, admitted_at_us);
                let retained_previous = matches!(
                    disposition,
                    super::change::SeriesDisposition::RevisedPrevious
                        | super::change::SeriesDisposition::Confirmed
                ) && self
                    .latest
                    .is_some_and(|v| details.period_end_us < v.details.period_end_us);
                self.regressed = !retained_previous
                    && self
                        .latest
                        .is_some_and(|old| details.period_end_us < old.details.period_end_us);
                if retained_previous {
                    self.request_limitations = LimitationSet::default();
                } else if !self.regressed {
                    if self
                        .latest
                        .is_none_or(|old| details.period_end_us > old.details.period_end_us)
                    {
                        self.periods = self.periods.checked_add(1).unwrap_or_else(|| {
                            self.overflow = true;
                            u64::MAX
                        });
                    }
                    self.latest = Some(fact);
                    self.request_limitations = LimitationSet::default();
                }
            }
            ObservationPayload::GlobalAccountQuality(details) => {
                // A late unknown receipt still revokes authority; Healthy never clears it.
                self.unknown = self.unknown.max(details.unknown_lineage_overflows);
                if let Some(request) = details.request_sequence
                    && request >= self.request
                    && details.kind != K::UnknownLineage
                {
                    self.request = request;
                    self.request_limitations = details.limitations();
                }
                if details.assessment_sequence > self.assessment {
                    self.assessment = details.assessment_sequence;
                    self.quality = Some(GlobalAccountQualityFact {
                        header: observation.header,
                        details,
                    });
                }
                if details.assessment_sequence > self.source_assessment
                    && details.request_sequence.is_none()
                    && details.kind != K::UnknownLineage
                    && details
                        .telemetry
                        .is_none_or(|t| t.last_request_sequence >= self.request)
                {
                    self.source_assessment = details.assessment_sequence;
                    self.source_limitations = details.limitations();
                }
            }
            _ => unreachable!("supported F1 input"),
        }
        true
    }
    /// One fixed-size snapshot; expired samples stay diagnostic, not authoritative.
    /// Clock regressions expose unavailable ages rather than inventing timestamps.
    pub fn snapshot(&self, now_us: u64) -> Option<GlobalAccountObservationSnapshot> {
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
                .global_account_ratio_stale_after_us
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
        Some(GlobalAccountObservationSnapshot {
            schema_version: 1,
            settings_revision: self.settings.revision(),
            settings_fingerprint: self.settings.fingerprint(),
            source_generation: self.generation,
            assessed_at_us: now_us,
            latest: self.latest,
            quality: self.quality,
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
    fn enabled(&self) -> bool {
        self.settings
            .candidate()
            .observation_policy
            .global_account_ratio_sampler
    }
    /// Qualified descriptive change from this same full Settings authority.
    pub fn change_snapshot(&self, now_us: u64) -> Option<ChangeSnapshot> {
        self.snapshot_pair(now_us).map(|(_, change)| change)
    }
    /// One raw assessment and its cached, operationally qualified change.
    pub fn snapshot_pair(
        &self,
        now_us: u64,
    ) -> Option<(GlobalAccountObservationSnapshot, ChangeSnapshot)> {
        let raw = self.snapshot(now_us)?;
        Some((
            raw,
            qualify(self.series.snapshot(now_us), &raw, self.applications),
        ))
    }
}
#[cfg(test)]
#[path = "state_change_spec.rs"]
pub(super) mod change_spec;
#[cfg(test)]
#[path = "state_spec.rs"]
mod spec;
