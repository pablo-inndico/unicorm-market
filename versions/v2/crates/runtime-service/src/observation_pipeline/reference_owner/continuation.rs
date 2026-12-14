//! Complete cold Reference shell, not a snapshot-derived reducer or durable seed.
use super::ReferenceOwner;
use crate::observation_pipeline::shell_state::ShellStateError;
use crate::observation_pipeline::shell_state::{ensure, known, reference_identity};
use v2_market_observation::{
    MarketFamily, ReferenceAdmission, ReferenceFact, ReferenceSourceQuality, SourceRoute,
};
use v2_market_observation::{
    ReferenceContinuationState, ReferenceObservationReducer, ReferenceObservationSnapshot,
};
use v2_runtime_core::SharedSettingsSnapshot;
pub(in crate::observation_pipeline) mod codec;
mod validation;

/// Actual domain state and independent cached publication under full Settings.
#[derive(Clone, Debug, PartialEq)]
pub(in crate::observation_pipeline) struct ReferenceShellState {
    pub schema_version: u32,
    pub settings: SharedSettingsSnapshot,
    pub domain: ReferenceContinuationState,
    pub stale_after_us: u64,
    pub max_cross_source_skew_us: u64,
    pub next_admission_ordinal: u64,
    pub latest: Option<ReferenceObservationSnapshot>,
}
impl ReferenceShellState {
    pub const SCHEMA_VERSION: u32 = 1;
}

impl TryFrom<(&ReferenceOwner, &SharedSettingsSnapshot, u64)> for ReferenceShellState {
    type Error = ShellStateError;
    /// Copies actual state without timer admission, cache refresh or I/O.
    /// Supplied Settings equality is not original allocation/fence authentication.
    fn try_from(
        (owner, settings, cut): (&ReferenceOwner, &SharedSettingsSnapshot, u64),
    ) -> Result<Self, Self::Error> {
        let state = Self {
            schema_version: Self::SCHEMA_VERSION,
            settings: settings.clone(),
            domain: owner.reducer.export_continuation(settings, cut)?,
            stale_after_us: owner.stale_after_us,
            max_cross_source_skew_us: owner.max_cross_source_skew_us,
            next_admission_ordinal: owner.next_admission_ordinal,
            latest: owner.latest,
        };
        validation::state(&state, settings, cut)?;
        Ok(state)
    }
}
impl TryFrom<(ReferenceShellState, &SharedSettingsSnapshot, u64)> for ReferenceOwner {
    type Error = ShellStateError;
    /// Cold transactional construction; never replaces a live owner or replays facts.
    fn try_from(
        (state, settings, cut): (ReferenceShellState, &SharedSettingsSnapshot, u64),
    ) -> Result<Self, Self::Error> {
        validation::state(&state, settings, cut)?;
        let reducer =
            ReferenceObservationReducer::restore_continuation(state.domain, settings, cut)?;
        Ok(Self {
            point_witness: super::ReferencePointWitness::new(settings),
            trade_witness: super::ReferenceTradeWitness::new(settings),
            reducer,
            stale_after_us: state.stale_after_us,
            max_cross_source_skew_us: state.max_cross_source_skew_us,
            next_admission_ordinal: state.next_admission_ordinal,
            latest: state.latest,
        })
    }
}

#[cfg(test)]
#[path = "continuation_spec.rs"]
mod spec;

/// Structural branch/input validation only; no duplicated reconciliation formula.
fn reconciliation(c: &ReferenceObservationSnapshot) -> Result<(), ShellStateError> {
    use crate::observation_pipeline::shell_state::metric;
    use v2_market_observation::{FormulaId, LimitationCode, MetricId, ObservationAvailability};
    use v2_runtime_core::MeasurementUnit;
    let Some(p) = c.periods.latest else {
        return ensure(
            c.periods.latest_reconciliation.is_none(),
            "reference.cache.reconciliation.presence",
        );
    };
    let r = c
        .periods
        .latest_reconciliation
        .ok_or(ShellStateError::Invalid(
            "reference.cache.reconciliation.presence",
        ))?;
    let end = p
        .period_start_us
        .checked_add(p.period.duration_us())
        .ok_or(ShellStateError::Invalid(
            "reference.cache.reconciliation.end",
        ))?;
    let cp = c
        .periods
        .checkpoints
        .iter()
        .flatten()
        .find(|cp| cp.period_end_us == end);
    ensure(
        r.provider_input == Some(p.identity)
            && r.spot_input == cp.and_then(|cp| cp.spot.map(|v| v.fact.identity))
            && r.perpetual_input == cp.and_then(|cp| cp.perpetual.map(|v| v.fact.identity))
            && r.metric.observed_at_us == end
            && r.metric.identity.metric == MetricId::ProviderBasisReconciliation
            && r.metric.identity.formula == FormulaId::ProviderBasisReconciliationV1
            && r.metric.identity.unit == MeasurementUnit::BasisPoints
            && r.metric.identity.window_us == p.period.duration_us(),
        "reference.cache.reconciliation.identity",
    )?;
    // The observed time is a scheduled period end, not a newly observed fact.
    metric(&r.metric, end)?;
    let mut limits = p.limitations;
    if let Some(cp) = cp {
        for code in cp.basis.metric.limitations.iter() {
            limits.insert(code);
        }
    }
    let (availability, has_value) = if !p.closed_at_confirmation {
        limits.insert(LimitationCode::ProvisionalProviderPeriod);
        (ObservationAvailability::Unavailable, false)
    } else if let Some(cp) = cp {
        if cp.basis.metric.value.is_none() {
            (cp.basis.metric.availability, false)
        } else if r.metric.value.is_some() {
            (ObservationAvailability::Authoritative, true)
        } else {
            limits.insert(LimitationCode::ArithmeticOverflow);
            (ObservationAvailability::Unavailable, false)
        }
    } else {
        limits.insert(LimitationCode::NotComparablePeriod);
        (ObservationAvailability::Unavailable, false)
    };
    ensure(
        r.metric.availability == availability
            && r.metric.value.is_some() == has_value
            && r.metric.limitations == limits,
        "reference.cache.reconciliation.branch",
    )
}

#[derive(Clone, Copy)]
enum CachedInput {
    Fact(ReferenceFact),
    Quality(ReferenceSourceQuality),
}
impl CachedInput {
    fn validate(
        self,
        at: ReferenceAdmission,
        s: &SharedSettingsSnapshot,
        cut: u64,
    ) -> Result<(), ShellStateError> {
        let positive = |v: f64| v.is_finite() && v > 0.0;
        let nonnegative = |v: f64| v.is_finite() && v >= 0.0;
        let (identity, market, route, valid) = match self {
            Self::Fact(f) => {
                let (market, route, valid) = match f {
                    ReferenceFact::SpotTrade(v) => (
                        MarketFamily::Spot,
                        SourceRoute::SpotPublicTrade,
                        positive(v.price) && nonnegative(v.quantity) && known(v.limitations),
                    ),
                    ReferenceFact::PerpetualTrade(v) => (
                        MarketFamily::UsdM,
                        SourceRoute::FuturesPublicTrade,
                        positive(v.price) && nonnegative(v.quantity) && known(v.limitations),
                    ),
                    ReferenceFact::Mark(v) => (
                        MarketFamily::UsdM,
                        SourceRoute::MarkPrice,
                        positive(v.price),
                    ),
                    ReferenceFact::Index(v) => (
                        MarketFamily::UsdM,
                        SourceRoute::MarkPrice,
                        positive(v.price),
                    ),
                    ReferenceFact::EstimatedSettlement(v) => (
                        MarketFamily::UsdM,
                        SourceRoute::MarkPrice,
                        positive(v.price),
                    ),
                    ReferenceFact::CurrentFunding(v) => (
                        MarketFamily::UsdM,
                        SourceRoute::MarkPrice,
                        v.funding_rate.is_none_or(f64::is_finite),
                    ),
                    ReferenceFact::FundingPolicy(v) => (
                        MarketFamily::UsdM,
                        SourceRoute::FundingPolicy,
                        v.adjusted_rate_cap.is_finite()
                            && v.adjusted_rate_floor.is_finite()
                            && v.adjusted_rate_cap >= v.adjusted_rate_floor
                            && v.funding_interval_hours > 0,
                    ),
                    ReferenceFact::ProviderBasis(v) => (
                        MarketFamily::UsdM,
                        SourceRoute::ProviderBasis,
                        positive(v.index_price)
                            && positive(v.futures_price)
                            && v.absolute_basis.is_finite()
                            && v.basis_rate.is_finite()
                            && v.annualized_basis_rate.is_none_or(f64::is_finite)
                            && known(v.limitations),
                    ),
                };
                (f.identity(), market, route, valid)
            }
            Self::Quality(q) => (
                q.identity,
                MarketFamily::UsdM,
                q.identity.source.route,
                q.is_semantically_valid() && known(q.limitations),
            ),
        };
        ensure(
            valid && reference_identity(identity, at, s, cut, market, route),
            "reference.cache.input",
        )
    }
    fn compatible(self, other: Self) -> bool {
        match (self, other) {
            (Self::Quality(a), Self::Quality(b)) => a == b,
            (Self::Fact(a), Self::Fact(b)) => {
                crate::observation_pipeline::shell_state::reference_fact_compatible(a, b)
            }
            _ => false,
        }
    }
}

fn domain_rows(d: &ReferenceContinuationState) -> [Option<(ReferenceAdmission, CachedInput)>; 20] {
    macro_rules! f {
        ($v:expr, $k:ident) => {
            $v.map(|v| (v.admission, CachedInput::Fact(ReferenceFact::$k(v.fact))))
        };
    }
    let cp = d.periods.checkpoints.frozen;
    [
        f!(d.spot, SpotTrade),
        f!(d.perpetual, PerpetualTrade),
        f!(d.mark, Mark),
        f!(d.index, Index),
        f!(d.settlement, EstimatedSettlement),
        f!(d.funding, CurrentFunding),
        f!(d.funding_policy, FundingPolicy),
        d.funding_policy_quality
            .map(|v| (v.admission, CachedInput::Quality(v.fact))),
        d.provider_basis_quality
            .map(|v| (v.admission, CachedInput::Quality(v.fact))),
        d.periods.retained[0].map(|v| {
            (
                v.admission,
                CachedInput::Fact(ReferenceFact::ProviderBasis(v)),
            )
        }),
        d.periods.retained[1].map(|v| {
            (
                v.admission,
                CachedInput::Fact(ReferenceFact::ProviderBasis(v)),
            )
        }),
        d.periods.retained[2].map(|v| {
            (
                v.admission,
                CachedInput::Fact(ReferenceFact::ProviderBasis(v)),
            )
        }),
        f!(d.periods.checkpoints.latest_spot, SpotTrade),
        f!(d.periods.checkpoints.latest_perpetual, PerpetualTrade),
        f!(cp[0].and_then(|v| v.spot), SpotTrade),
        f!(cp[0].and_then(|v| v.perpetual), PerpetualTrade),
        f!(cp[1].and_then(|v| v.spot), SpotTrade),
        f!(cp[1].and_then(|v| v.perpetual), PerpetualTrade),
        f!(cp[2].and_then(|v| v.spot), SpotTrade),
        f!(cp[2].and_then(|v| v.perpetual), PerpetualTrade),
    ]
}
