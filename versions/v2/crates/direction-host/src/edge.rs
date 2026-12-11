//! The edge between the two worlds. The accepted snapshots speak the
//! measurement vocabulary of `runtime-core` (`MeasurementUnit`); the pieces
//! speak plain numbers in canonical units (microseconds, basis points,
//! quote, base, fraction, ratio). Every reading crosses here, by name, and
//! is refused when its declared unit is not the one the piece expects. No
//! other module of the host converts or reinterprets a unit.
use v2_entry_signals::pieces::{Frozen, Measured};
use v2_runtime_core::{
    EvidenceAuthority, EvidenceFamilySnapshot, EvidenceSnapshot, MeasurementUnit,
};

/// One named metric of `family` in the unit the caller expects, frozen at
/// the exchange time of the family. A family that is warming or unavailable,
/// or a metric without a value, warms up; a family whose sources disagree
/// is invalid. A stale family is still read: the piece expires the reading
/// by its own validity window on the exchange clock.
fn metric(family: &EvidenceFamilySnapshot, name: &str, unit: MeasurementUnit) -> Frozen<f64> {
    let measured = match family.metric(name) {
        _ if family.authority == EvidenceAuthority::Disagreement => Measured::Invalid,
        _ if matches!(
            family.authority,
            EvidenceAuthority::Warming | EvidenceAuthority::Unavailable
        ) =>
        {
            Measured::WarmingUp
        }
        Some(metric) if metric.unit != unit => Measured::Invalid,
        Some(metric) if metric.value.is_none() => Measured::WarmingUp,
        Some(metric) => match metric.value {
            Some(value) if value.is_finite() => Measured::Ready(value),
            _ => Measured::Invalid,
        },
        None => Measured::WarmingUp,
    };
    Frozen::new(measured, family.event_time_us)
}

/// Input of the `trade_imbalance` piece: `buy_sell_imbalance` of the
/// executed-flow evidence, a ratio in `[-1, 1]`, passed as it is.
#[must_use]
pub fn trade_imbalance(evidence: &EvidenceSnapshot) -> Frozen<f64> {
    metric(
        &evidence.executed_flow,
        "buy_sell_imbalance",
        MeasurementUnit::Ratio,
    )
}

/// Input of the `trade_count_imbalance` piece: `side_persistence` of the
/// executed-flow evidence, a ratio in `[-1, 1]`, passed as it is.
#[must_use]
pub fn trade_count_imbalance(evidence: &EvidenceSnapshot) -> Frozen<f64> {
    metric(
        &evidence.executed_flow,
        "side_persistence",
        MeasurementUnit::Ratio,
    )
}

/// Input of the `spot_perp_basis` piece: `divergence_bps` of the
/// spot-perpetual evidence, in basis points, passed as it is.
#[must_use]
pub fn spot_perp_basis_bps(evidence: &EvidenceSnapshot) -> Frozen<f64> {
    metric(
        &evidence.spot_perpetual,
        "divergence_bps",
        MeasurementUnit::BasisPoints,
    )
}
