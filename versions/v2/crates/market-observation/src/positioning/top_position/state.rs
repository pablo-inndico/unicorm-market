//! Constant-space pure F3 owner. No exchange, storage, clocks or polling.
use super::{TopTraderPositionInput, TopTraderPositionObservation};
use super::{
    change_qualification::{QualifiedTopTraderPositionChangeSnapshot as ChangeSnapshot, qualify},
    quality::TopTraderPositionQualityKind as K,
    snapshot::{
        TopTraderPositionFact, TopTraderPositionObservationSnapshot, TopTraderPositionQualityFact,
    },
};
use crate::{LimitationCode as L, LimitationSet, ObservationAvailability as A};
use std::sync::Arc;
use v2_runtime_core::SharedSettingsSnapshot;

/// One independently disableable F3 owner retaining the full applied allocation.
/// Provider receipt and assessment ordinals are deliberately independent.
pub struct TopTraderPositionState {
    settings: SharedSettingsSnapshot,
    series: super::change::TopTraderPositionSeries,
    generation: u64,
    request: u64,
    assessment: u64,
    source_assessment: u64,
    last_admission: u64,
    applications: Option<u64>,
    latest: Option<TopTraderPositionFact>,
    quality: Option<TopTraderPositionQualityFact>,
    receipts: u64,
    periods: u64,
    unknown: u64,
    request_limitations: LimitationSet,
    source_limitations: LimitationSet,
    regressed: bool,
    overflow: bool,
    access_refusal: Option<TopTraderPositionQualityFact>,
}
impl TopTraderPositionState {
    /// Construction does not start a source or silently upgrade legacy policy.
    pub fn new(settings: SharedSettingsSnapshot) -> Self {
        Self {
            series: super::change::TopTraderPositionSeries::new(settings.clone()),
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
            access_refusal: None,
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
        observation: TopTraderPositionObservation,
        settings: &SharedSettingsSnapshot,
        admitted_at_us: u64,
    ) -> bool {
        let source = observation.header.sample.source;
        let supported = match observation.payload {
            TopTraderPositionInput::Provider(v) => {
                self.settings.schema_version() >= 9 && v.matches_header(&observation.header)
            }
            TopTraderPositionInput::Quality(v) => {
                (self.settings.schema_version() >= 9 || v.kind == K::PolicyUpgradeRequired)
                    && v.matches_header(&observation.header)
            }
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
            && matches!(observation.payload, TopTraderPositionInput::Provider(v) if v.request_sequence <= self.request)
        {
            return false;
        }
        if source.source_generation > self.generation {
            *self = Self::new(self.settings.clone());
            self.generation = source.source_generation;
        }
        self.last_admission = admitted_at_us;
        if let TopTraderPositionInput::Quality(details) = observation.payload
            && matches!(details.kind, K::MissingCredential | K::AccessRejected)
            && self.access_refusal.is_none()
        {
            self.access_refusal = Some(TopTraderPositionQualityFact {
                header: observation.header,
                details,
            });
        }
        self.applications = self.applications.and_then(|n| n.checked_add(1));
        if self.applications.is_none() {
            self.overflow = true;
            return true;
        }
        match observation.payload {
            TopTraderPositionInput::Provider(details) => {
                self.request = details.request_sequence;
                self.receipts = self.receipts.checked_add(1).unwrap_or_else(|| {
                    self.overflow = true;
                    u64::MAX
                });
                let fact = TopTraderPositionFact {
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
            TopTraderPositionInput::Quality(details) => {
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
                    self.quality = Some(TopTraderPositionQualityFact {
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
        }
        true
    }
}
#[path = "state_snapshot.rs"]
mod snapshot_view;

#[cfg(test)]
#[path = "state_change_spec.rs"]
pub(super) mod change_spec;
#[cfg(test)]
#[path = "state_spec.rs"]
mod spec;

#[cfg(test)]
#[path = "access_spec.rs"]
mod access_spec;
