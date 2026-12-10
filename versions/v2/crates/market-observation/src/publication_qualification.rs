//! Copied publication decisions, never live producer capabilities.
use crate::{
    DataClass, LimitationCode, MetricSnapshot, ObservationAvailability, ProviderSampleIdentity,
};

/// Version of the optional qualification metadata, independent of wire schemas.
pub const PUBLICATION_QUALIFICATION_SCHEMA: u16 = 1;

/// Actual trade authority decisions used by one publication pass.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct TradePublicationQualification {
    pub current: bool,
    pub lost: bool,
}
impl TradePublicationQualification {
    /// Apply the existing publication suppression without calculating a value.
    pub fn apply(self, metric: &mut MetricSnapshot) {
        if self.lost {
            suppress_point(metric, false);
        } else if !self.current {
            suppress_point(metric, true);
        }
    }
}

/// Actual reference gates; the selected input identities stay in Reference state.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ReferencePublicationQualification {
    pub basis: TradePublicationQualification,
    pub premium_current: bool,
}

/// OI point gates and the independently evaluated source-health refusal.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct OpenInterestPublicationQualification {
    pub relative_current: bool,
    pub marked_current: bool,
    pub quality_blocked: bool,
}
impl OpenInterestPublicationQualification {
    /// Qualify one already-calculated OI metric using its observed gate.
    pub fn apply(self, metric: &mut MetricSnapshot, marked: bool) {
        if !(if marked {
            self.marked_current
        } else {
            self.relative_current
        }) {
            suppress_point(metric, self.quality_blocked);
        }
    }
}

/// Selected RPI input and actual cached-owner freshness decoration.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct RpiPublicationQualification {
    pub input: Option<ProviderSampleIdentity>,
    pub trade: TradePublicationQualification,
    pub owner_stale: [bool; 2],
}

/// Bounded optional evidence from the SAME qualification pass and immutable root.
/// Missing/unsupported metadata cannot establish healthy publication authority.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PublicationQualificationSnapshot {
    pub schema_version: u16,
    pub data_class: DataClass,
    pub reference: Option<ReferencePublicationQualification>,
    pub open_interest: Option<OpenInterestPublicationQualification>,
    pub executed_trade: Option<RpiPublicationQualification>,
}

/// Suppress an already-calculated point metric; preserve earlier limitations.
pub fn suppress_point(metric: &mut MetricSnapshot, quality_blocked: bool) {
    metric.value = None;
    metric.limitations.insert(if quality_blocked {
        LimitationCode::SourceUnavailable
    } else {
        LimitationCode::AdmissionLoss
    });
    if metric.availability == ObservationAvailability::Authoritative {
        metric.availability = ObservationAvailability::Partial;
    }
}

#[cfg(test)]
#[path = "publication_qualification_spec.rs"]
mod spec;
