//! The edge between the two worlds. The accepted snapshots speak the
//! measurement vocabulary of `runtime-core` (`MeasurementUnit`); the pieces
//! speak plain numbers in canonical units (microseconds, basis points,
//! quote, base, fraction, ratio). Every reading crosses here, by name, and
//! is refused when its declared unit is not the one the piece expects. No
//! other module of the host converts or reinterprets a unit.
use v2_entry_signals::pieces::{Frozen, Measured};
use v2_runtime_core::{EvidenceFamilySnapshot, EvidenceSnapshot, MeasurementUnit};

/// One named metric of `family` in the unit the caller expects, frozen at
/// the exchange time of the family.
fn metric(family: &EvidenceFamilySnapshot, name: &str, unit: MeasurementUnit) -> Frozen<f64> {
    let measured = match family.metric(name) {
        Some(metric) if metric.unit != unit => Measured::Invalid,
        Some(metric) => match metric.value {
            Some(value) if value.is_finite() => Measured::Ready(value),
            _ => Measured::Invalid,
        },
        None => Measured::Invalid,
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
