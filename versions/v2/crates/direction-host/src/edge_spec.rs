//! Every reading crosses the edge by name and in its declared unit.
use v2_entry_signals::pieces::{Frozen, Measured};
use v2_runtime_core::{
    EvidenceAuthority, EvidenceFamilySnapshot, EvidenceMetric, EvidenceSnapshot, MeasurementUnit,
};

use crate::{edge, edge_units};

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

pub(crate) fn quote(family: &mut EvidenceFamilySnapshot, name: &str, value: f64) {
    put(family, name, Some(value), MeasurementUnit::QuoteAmount);
}

#[test]
fn quote_amounts_cross_together_and_one_bad_part_spoils_the_reading() {
    use v2_entry_signals::pieces::{BookFlow, LiquidatedNotional};
    let mut evidence = EvidenceSnapshot::unavailable();
    quote(&mut evidence.liquidity, "multi_level_ofi_quote", 30.0);
    quote(&mut evidence.liquidity, "depth_addition_quote", 70.0);
    quote(&mut evidence.liquidity, "depth_reduction_quote", 40.0);
    quote(
        &mut evidence.forced_flow,
        "observed_buy_liquidation_quote",
        900.0,
    );
    quote(
        &mut evidence.forced_flow,
        "observed_sell_liquidation_quote",
        100.0,
    );
    let flow = BookFlow {
        net_quote: 30.0,
        added_quote: 70.0,
        reduced_quote: 40.0,
    };
    assert_eq!(
        edge::book_flow(&evidence),
        Frozen::new(Measured::Ready(flow), T0)
    );
    let forced = LiquidatedNotional {
        buy_quote: 900.0,
        sell_quote: 100.0,
    };
    assert_eq!(
        edge::liquidated_notional(&evidence),
        Frozen::new(Measured::Ready(forced), T0)
    );

    put(
        &mut evidence.liquidity,
        "depth_addition_quote",
        Some(70.0),
        MeasurementUnit::BaseQuantity,
    );
    assert_eq!(
        edge::book_flow(&evidence),
        Frozen::new(Measured::Invalid, T0)
    );
    put(
        &mut evidence.forced_flow,
        "observed_sell_liquidation_quote",
        None,
        MeasurementUnit::QuoteAmount,
    );
    assert_eq!(
        edge::liquidated_notional(&evidence),
        Frozen::new(Measured::WarmingUp, T0)
    );
}

pub(crate) fn book(
    bids: &[(f64, f64)],
    asks: &[(f64, f64)],
) -> v2_runtime_core::MarketStateSnapshot {
    use v2_runtime_core::{BookLevel, BookValidity, MarketStateSnapshot};
    let levels = |side: &[(f64, f64)]| {
        side.iter()
            .map(|(price, quantity)| BookLevel {
                price: *price,
                quantity: *quantity,
            })
            .collect()
    };
    MarketStateSnapshot {
        validity: BookValidity::Valid,
        last_exchange_time_us: T0,
        last_receive_time_us: T0 + 40_000,
        bids: levels(bids),
        asks: levels(asks),
        ..MarketStateSnapshot::default()
    }
}

#[test]
fn the_midpoint_is_the_mean_of_the_best_quotes_of_a_book_that_is_not_crossed() {
    let market = book(
        &[(99.98, 2.0), (99.93, 1.0)],
        &[(100.02, 3.0), (100.08, 1.0)],
    );
    assert_eq!(edge::midpoint(&market), Some(100.0));
    assert_eq!(edge::midpoint(&book(&[], &[(100.02, 3.0)])), None);
    assert_eq!(
        edge::midpoint(&book(&[(100.02, 1.0)], &[(100.02, 3.0)])),
        None
    );
    assert_eq!(
        edge::midpoint(&book(&[(f64::NAN, 1.0)], &[(100.02, 3.0)])),
        None
    );
}

#[test]
fn book_levels_become_bands_of_resting_quote_around_the_midpoint() {
    let market = book(
        &[(99.98, 2.0), (99.93, 1.0), (99.92, 1.0)],
        &[(100.02, 3.0), (100.08, 1.0)],
    );
    let bands = edge::price_bands(&market, 100.0, 5.0);
    let near = |actual: f64, expected: f64| assert!((actual - expected).abs() < 1e-9, "{actual}");
    assert_eq!(bands.len(), 4);
    // Asks first, nearest outward, then bids nearest outward.
    for (band, low, high, resting) in [
        (bands[0], 100.0, 100.05, 100.02 * 3.0),
        (bands[1], 100.05, 100.10, 100.08),
        (bands[2], 99.95, 100.0, 99.98 * 2.0),
        (bands[3], 99.90, 99.95, 99.93 + 99.92),
    ] {
        near(band.low_price, low);
        near(band.high_price, high);
        // Base quantity times price is the quote amount resting in the band.
        near(band.resting_quote, resting);
        assert_eq!(
            (band.traded_quote, band.liquidated_quote, band.persistence),
            (0.0, 0.0, 1.0)
        );
    }
    assert!(edge::price_bands(&market, f64::NAN, 5.0).is_empty());
}

/// The canonical units of `runtime-core` and the local ones of
/// `entry-signals` are the same number: a value crosses unchanged, bit for
/// bit, in both directions. If either world changed a unit into a distinct
/// type or scale, this would stop compiling or fail.
#[test]
fn each_unit_crosses_the_edge_as_the_identity() {
    use v2_entry_signals::units as local;
    use v2_runtime_core as canonical;
    for value in [
        0.0,
        -0.0,
        1.0,
        -1.0,
        12.5,
        96_431.27,
        f64::MIN_POSITIVE,
        f64::MAX,
    ] {
        let price: local::PriceQuotePerBase =
            edge_units::price(value as canonical::PriceQuotePerBase);
        let base: local::BaseQuantity = edge_units::base(value as canonical::BaseQuantity);
        let quote: local::QuoteAmount = edge_units::quote(value as canonical::QuoteAmount);
        let bps: local::BasisPoints = edge_units::bps(value as canonical::BasisPoints);
        let ratio: local::Ratio = edge_units::ratio(value as canonical::Ratio);
        let fraction: local::Fraction = edge_units::fraction(value as canonical::Fraction);
        for crossed in [price, base, quote, bps, ratio, fraction] {
            assert_eq!(crossed.to_bits(), value.to_bits());
        }
    }
    for micros in [0_u64, 1, 1_796_774_400_000_000, u64::MAX] {
        let instant: local::UnixMicros = edge_units::instant(micros as canonical::UnixMicros);
        let duration: local::DurationMicros =
            edge_units::duration(micros as canonical::DurationMicros);
        assert_eq!((instant, duration), (micros, micros));
    }
}
