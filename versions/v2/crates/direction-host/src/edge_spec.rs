//! Every reading crosses the edge by name and in its declared unit.
use v2_entry_signals::pieces::{Frozen, Measured};
use v2_runtime_core::{
    EvidenceAuthority, EvidenceFamilySnapshot, EvidenceMetric, EvidenceSnapshot, MeasurementUnit,
};

use crate::edge;

pub(crate) const T0: u64 = 1_796_774_400_000_000;

pub(crate) fn put(
    family: &mut EvidenceFamilySnapshot,
    name: &str,
    value: Option<f64>,
    unit: MeasurementUnit,
) {
    family.authority = EvidenceAuthority::Authoritative;
    family.event_time_us = T0;
    family.metrics.retain(|metric| metric.name != name);
    family.metrics.push(EvidenceMetric {
        name: name.to_owned(),
        value,
        unit,
    });
}

fn flow(value: Option<f64>, unit: MeasurementUnit) -> EvidenceSnapshot {
    let mut evidence = EvidenceSnapshot::unavailable();
    put(
        &mut evidence.executed_flow,
        "buy_sell_imbalance",
        value,
        unit,
    );
    evidence
}

#[test]
fn a_ratio_crosses_as_it_is_at_the_exchange_time_of_its_family() {
    let read = edge::trade_imbalance(&flow(Some(0.4), MeasurementUnit::Ratio));
    assert_eq!(read, Frozen::new(Measured::Ready(0.4), T0));
}

#[test]
fn a_reading_in_another_unit_or_not_finite_is_refused() {
    for unit in [
        MeasurementUnit::Fraction,
        MeasurementUnit::BasisPoints,
        MeasurementUnit::QuoteAmount,
    ] {
        let read = edge::trade_imbalance(&flow(Some(0.4), unit));
        assert_eq!(read, Frozen::new(Measured::Invalid, T0), "{unit:?}");
    }
    let read = edge::trade_imbalance(&flow(Some(f64::NAN), MeasurementUnit::Ratio));
    assert_eq!(read, Frozen::new(Measured::Invalid, T0));
}
