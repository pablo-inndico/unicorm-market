//! Operational qualification over cached arithmetic; never source I/O or a formula owner.
use super::{
    change::{ChangeReason, TopTraderAccountChangeSnapshot},
    snapshot::TopTraderAccountObservationSnapshot,
};
use crate::{LimitationCode as L, LimitationSet, MetricSnapshot, ObservationAvailability as A};

pub use crate::positioning::change_qualification::ChangeQualification;
/// One immutable descriptive output, numerically suppressed unless authoritative.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct QualifiedTopTraderAccountChangeSnapshot {
    pub series: TopTraderAccountChangeSnapshot,
    /// Per-generation applied-input count; zero is empty, None is exhausted.
    pub application_ordinal: Option<u64>,
    pub availability: A,
    pub limitations: LimitationSet,
    pub reason: ChangeQualification,
}
impl QualifiedTopTraderAccountChangeSnapshot {
    /// Copy the already-qualified value/metadata into the existing metric envelope.
    pub fn as_metric(&self) -> MetricSnapshot {
        MetricSnapshot {
            identity: self.series.identity,
            value: self.series.value,
            observed_at_us: self.series.assessed_at_us,
            availability: self.availability,
            limitations: self.limitations,
        }
    }
}
/// Join operational source authority with cached numerical readiness; no arithmetic.
pub fn qualify(
    mut series: TopTraderAccountChangeSnapshot,
    raw: &TopTraderAccountObservationSnapshot,
    application_ordinal: Option<u64>,
) -> QualifiedTopTraderAccountChangeSnapshot {
    use ChangeReason as R;
    if series.current.is_none() && series.source_generation == 0 {
        series.source_generation = raw.source_generation;
    }
    let current_matches = match (series.current, raw.latest) {
        (None, None) => true,
        (Some(left), Some(right)) => left.fact == right && same_value_bits(left.fact, right),
        _ => false,
    };
    let coherent = series.schema_version == 1
        && raw.schema_version == 1
        && (application_ordinal != Some(0) || raw.source_generation == 0)
        && series.identity
            == crate::MetricIdentity::new(
                crate::MetricId::TopTraderAccountRatioChange,
                crate::FormulaId::RatioChangeV1,
                v2_runtime_core::MeasurementUnit::Ratio,
                super::TOP_TRADER_ACCOUNT_PERIOD_US,
            )
            .expect("fixed registered F2 formula")
        && series.settings_revision == raw.settings_revision
        && series.settings_fingerprint == raw.settings_fingerprint
        && series.source_generation == raw.source_generation
        && series.assessed_at_us == raw.assessed_at_us
        && (series.reason == R::Exhausted
            || current_matches && series.distinct_periods == raw.distinct_periods)
        && (series.reason != R::Ready
            || series
                .value
                .map_or(raw.availability != A::Authoritative, |v| {
                    v.is_finite() && v >= -1.0
                }));
    let (availability, reason, limitation) = if !coherent {
        (
            A::Unavailable,
            ChangeQualification::IncompatibleIdentity,
            Some(L::SourceUnavailable),
        )
    } else if application_ordinal.is_none() {
        (
            A::Unavailable,
            ChangeQualification::Numerical(R::Exhausted),
            Some(L::ArithmeticOverflow),
        )
    } else if raw.availability != A::Authoritative {
        (
            raw.availability,
            ChangeQualification::SourceUnavailable,
            Some(L::SourceUnavailable),
        )
    } else {
        let (availability, limitation) = match series.reason {
            R::Ready => (A::Authoritative, None),
            R::MissingPredecessor | R::Gap => (A::Warming, Some(L::NotComparablePeriod)),
            R::ZeroPredecessor => (A::Unavailable, Some(L::ZeroDenominator)),
            R::ArithmeticOverflow | R::Exhausted => (A::Unavailable, Some(L::ArithmeticOverflow)),
            R::Stale => (A::Stale, Some(L::StaleInput)),
            R::ClockRegression => (A::Unavailable, Some(L::SourceUnavailable)),
        };
        (
            availability,
            ChangeQualification::Numerical(series.reason),
            limitation,
        )
    };
    let mut limitations = raw.limitations;
    if let Some(limitation) = limitation {
        limitations.insert(limitation);
    }
    if availability != A::Authoritative {
        series.value = None;
    }
    QualifiedTopTraderAccountChangeSnapshot {
        series,
        application_ordinal,
        availability,
        limitations,
        reason,
    }
}
fn same_value_bits(
    a: super::snapshot::TopTraderAccountFact,
    b: super::snapshot::TopTraderAccountFact,
) -> bool {
    let a = a.details;
    let b = b.details;
    [
        a.long_short_ratio.to_bits(),
        a.long_account_fraction.to_bits(),
        a.short_account_fraction.to_bits(),
    ] == [
        b.long_short_ratio.to_bits(),
        b.long_account_fraction.to_bits(),
        b.short_account_fraction.to_bits(),
    ]
}
/// Apply the existing final ingress gates without altering provider facts or clocks.
pub fn apply_publication_gate(
    raw: &mut super::snapshot::TopTraderAccountObservationSnapshot,
    gate: super::snapshot::TopTraderAccountPublicationGate,
) {
    if gate.ingress_generation > raw.source_generation {
        raw.availability = A::Warming;
        raw.limitations.insert(L::SourceUnavailable);
    }
    if !gate.ingress_authoritative {
        raw.availability = A::Unavailable;
        raw.limitations.insert(L::AdmissionLoss);
    }
}

#[cfg(test)]
#[path = "change_qualification_spec.rs"]
mod spec;
