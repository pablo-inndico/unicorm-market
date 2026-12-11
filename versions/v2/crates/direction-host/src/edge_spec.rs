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

#[test]
fn a_reading_that_is_not_there_yet_warms_up_and_a_disputed_family_is_invalid() {
    let missing = edge::trade_imbalance(&flow(None, MeasurementUnit::Ratio));
    assert_eq!(missing, Frozen::new(Measured::WarmingUp, T0));
    let absent = edge::trade_imbalance(&EvidenceSnapshot::unavailable());
    assert_eq!(absent, Frozen::new(Measured::WarmingUp, 0));
    for (authority, expected) in [
        (EvidenceAuthority::Warming, Measured::WarmingUp),
        (EvidenceAuthority::Unavailable, Measured::WarmingUp),
        (EvidenceAuthority::Disagreement, Measured::Invalid),
        (EvidenceAuthority::Partial, Measured::Ready(0.4)),
        (EvidenceAuthority::Stale, Measured::Ready(0.4)),
    ] {
        let mut evidence = flow(Some(0.4), MeasurementUnit::Ratio);
        evidence.executed_flow.authority = authority;
        assert_eq!(
            edge::trade_imbalance(&evidence),
            Frozen::new(expected, T0),
            "{authority:?}"
        );
    }
}

#[test]
fn each_single_metric_piece_reads_its_own_metric_in_its_own_unit() {
    let mut evidence = EvidenceSnapshot::unavailable();
    put(
        &mut evidence.executed_flow,
        "side_persistence",
        Some(-0.25),
        MeasurementUnit::Ratio,
    );
    put(
        &mut evidence.spot_perpetual,
        "divergence_bps",
        Some(3.5),
        MeasurementUnit::BasisPoints,
    );
    assert_eq!(
        edge::trade_count_imbalance(&evidence),
        Frozen::new(Measured::Ready(-0.25), T0)
    );
    assert_eq!(
        edge::spot_perp_basis_bps(&evidence),
        Frozen::new(Measured::Ready(3.5), T0)
    );
    put(
        &mut evidence.spot_perpetual,
        "divergence_bps",
        Some(3.5),
        MeasurementUnit::Ratio,
    );
    assert_eq!(
        edge::spot_perp_basis_bps(&evidence),
        Frozen::new(Measured::Invalid, T0)
    );
}
