//! Cold shell validation only; no live owner, transport or journal authority.
pub(super) mod codec;
use v2_market_observation::ReferenceFact;
use v2_market_observation::{
    LimitationSet, MetricSnapshot, OpenInterestStateError, ReferenceContinuationError,
    RpiContinuationError,
};
use v2_market_observation::{
    MarketFamily, ProviderSampleIdentity, ReferenceAdmission, SourceRoute,
};
use v2_runtime_core::SharedSettingsSnapshot;

/// Structural rejection before a partially restored owner can be exposed.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum ShellStateError {
    Invalid(&'static str),
    Rpi(RpiContinuationError),
    Reference(ReferenceContinuationError),
    OpenInterest(OpenInterestStateError),
}
impl std::fmt::Display for ShellStateError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "observation shell: {self:?}")
    }
}
impl std::error::Error for ShellStateError {}
impl From<RpiContinuationError> for ShellStateError {
    fn from(value: RpiContinuationError) -> Self {
        Self::Rpi(value)
    }
}
impl From<ReferenceContinuationError> for ShellStateError {
    fn from(value: ReferenceContinuationError) -> Self {
        Self::Reference(value)
    }
}
impl From<OpenInterestStateError> for ShellStateError {
    fn from(value: OpenInterestStateError) -> Self {
        Self::OpenInterest(value)
    }
}
pub(super) fn ensure(valid: bool, path: &'static str) -> Result<(), ShellStateError> {
    valid.then_some(()).ok_or(ShellStateError::Invalid(path))
}
pub(super) fn scope(
    actual: &SharedSettingsSnapshot,
    expected: &SharedSettingsSnapshot,
) -> Result<(), ShellStateError> {
    ensure(actual.as_ref() == expected.as_ref(), "settings")
}
pub(super) fn metric(value: &MetricSnapshot, cut: u64) -> Result<(), ShellStateError> {
    ensure(value.observed_at_us <= cut, "metric.time")?;
    ensure(value.value.is_none_or(f64::is_finite), "metric.value")?;
    ensure(
        LimitationSet::from_codes(value.limitations.iter()) == value.limitations,
        "metric.limitations",
    )
}

pub(super) fn reference_fact_compatible(a: ReferenceFact, b: ReferenceFact) -> bool {
    if std::mem::discriminant(&a) == std::mem::discriminant(&b) {
        a == b && reference_bits(a) == reference_bits(b)
    } else {
        reference_bundle(a) && reference_bundle(b) && a.identity() == b.identity()
    }
}
fn reference_bundle(v: ReferenceFact) -> bool {
    matches!(
        v,
        ReferenceFact::Mark(_)
            | ReferenceFact::Index(_)
            | ReferenceFact::EstimatedSettlement(_)
            | ReferenceFact::CurrentFunding(_)
    )
}
fn reference_bits(v: ReferenceFact) -> [Option<u64>; 5] {
    let raw = match v {
        ReferenceFact::SpotTrade(v) => [Some(v.price), Some(v.quantity), None, None, None],
        ReferenceFact::PerpetualTrade(v) => [Some(v.price), Some(v.quantity), None, None, None],
        ReferenceFact::Mark(v) => [Some(v.price), None, None, None, None],
        ReferenceFact::Index(v) => [Some(v.price), None, None, None, None],
        ReferenceFact::EstimatedSettlement(v) => [Some(v.price), None, None, None, None],
        ReferenceFact::CurrentFunding(v) => [v.funding_rate, None, None, None, None],
        ReferenceFact::FundingPolicy(v) => [
            Some(v.adjusted_rate_cap),
            Some(v.adjusted_rate_floor),
            None,
            None,
            None,
        ],
        ReferenceFact::ProviderBasis(v) => [
            Some(v.index_price),
            Some(v.futures_price),
            Some(v.absolute_basis),
            Some(v.basis_rate),
            v.annualized_basis_rate,
        ],
    };
    raw.map(|v| v.map(f64::to_bits))
}

pub(super) fn known(value: LimitationSet) -> bool {
    LimitationSet::from_codes(value.iter()) == value
}
pub(super) fn precedes(a: ReferenceAdmission, b: Option<ReferenceAdmission>) -> bool {
    b.is_some_and(|b| {
        a.admission_ordinal > 0
            && a.admission_ordinal <= b.admission_ordinal
            && a.admission_time_us <= b.admission_time_us
            && (a.admission_ordinal != b.admission_ordinal
                || a.admission_time_us == b.admission_time_us)
    })
}
pub(super) fn reference_identity(
    v: ProviderSampleIdentity,
    at: ReferenceAdmission,
    s: &SharedSettingsSnapshot,
    cut: u64,
    market: MarketFamily,
    route: SourceRoute,
) -> bool {
    v.source.pair.as_str() == s.pair().as_str()
        && v.source.settings_revision == s.revision()
        && v.source.settings_fingerprint == s.fingerprint()
        && v.source.source_generation > 0
        && v.source.market_family == market
        && v.source.route == route
        && v.event_time_us <= v.receive_time_us
        && v.receive_time_us <= at.admission_time_us
        && at.admission_time_us <= cut
        && at.admission_ordinal > 0
}

#[cfg(test)]
mod spec {
    use super::*;
    use v2_market_observation::{FormulaId, MetricId, MetricIdentity, ObservationAvailability};
    use v2_runtime_core::{MeasurementUnit, SettingsCandidate, SettingsPort};

    #[test]
    fn full_settings_equality_is_checked_without_requiring_one_replay_allocation() {
        let s = SettingsPort::new()
            .apply(SettingsCandidate::minimal("BTCUSDT"))
            .unwrap();
        let copied = std::sync::Arc::new((*s).clone());
        assert!(!std::sync::Arc::ptr_eq(&s, &copied));
        assert_eq!(scope(&s, &copied), Ok(()));
        let mut c = s.candidate().clone();
        c.observation_policy.reference_queue_capacity += 1;
        let changed = SettingsPort::new().apply(c).unwrap();
        assert_eq!(
            scope(&s, &changed),
            Err(ShellStateError::Invalid("settings"))
        );
    }

    #[test]
    fn scalar_metadata_rejects_future_nonfinite_and_unknown_bits_without_normalizing_zero() {
        let good = MetricSnapshot {
            identity: MetricIdentity::new(
                MetricId::RpiExecutedQuantity,
                FormulaId::RpiExecutedQuantityV1,
                MeasurementUnit::BaseQuantity,
                1,
            )
            .unwrap(),
            value: Some(-0.0),
            observed_at_us: 10,
            availability: ObservationAvailability::Authoritative,
            limitations: LimitationSet::default(),
        };
        assert_eq!(metric(&good, 10), Ok(()));
        assert_eq!(good.value.unwrap().to_bits(), (-0.0f64).to_bits());
        assert!(metric(&good, 9).is_err());
        assert!(
            metric(
                &MetricSnapshot {
                    value: Some(f64::NAN),
                    ..good
                },
                10
            )
            .is_err()
        );
        assert!(
            metric(
                &MetricSnapshot {
                    limitations: LimitationSet::from_bits(1 << 63),
                    ..good
                },
                10
            )
            .is_err()
        );
    }
}
