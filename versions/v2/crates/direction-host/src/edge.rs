//! The edge between the two worlds. The accepted snapshots speak the
//! measurement vocabulary of `runtime-core` (`MeasurementUnit`); the pieces
//! speak plain numbers in canonical units (microseconds, basis points,
//! quote, base, fraction, ratio). Every reading crosses here, by name, and
//! is refused when its declared unit is not the one the piece expects. No
//! other module of the host converts or reinterprets a unit.
use crate::grid::BookLevels;
use v2_entry_signals::pieces::{BookFlow, Frozen, LiquidatedNotional, Measured};
use v2_entry_signals::{BestQuote, PriceBand};
use v2_runtime_core::{
    BookLevel, BookValidity, EvidenceAuthority, EvidenceFamilySnapshot, EvidenceSnapshot,
    MarketStateSnapshot, MeasurementUnit,
};

/// One named metric of `family` in the unit the caller expects, frozen at
/// the exchange time of the family. A family that is warming or unavailable,
/// or a metric without a value, warms up; a family whose sources disagree
/// is invalid. A stale family is still read: the piece expires the reading
/// by its own validity window on the exchange clock.
fn read(family: &EvidenceFamilySnapshot, name: &str, unit: MeasurementUnit) -> Measured<f64> {
    match family.metric(name) {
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
    }
}

fn metric(family: &EvidenceFamilySnapshot, name: &str, unit: MeasurementUnit) -> Frozen<f64> {
    Frozen::new(read(family, name, unit), family.event_time_us)
}

/// Several quote amounts of one family as one reading: invalid when any
/// part is invalid, warming up when any part is missing.
fn quotes<const N: usize>(family: &EvidenceFamilySnapshot, names: [&str; N]) -> Measured<[f64; N]> {
    let mut values = [0.0; N];
    let mut warming = false;
    for (value, name) in values.iter_mut().zip(names) {
        match read(family, name, MeasurementUnit::QuoteAmount) {
            Measured::Ready(read) => *value = read,
            Measured::WarmingUp => warming = true,
            Measured::Invalid => return Measured::Invalid,
        }
    }
    if warming {
        Measured::WarmingUp
    } else {
        Measured::Ready(values)
    }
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

/// Input of the `multi_level_ofi` piece: the net, added and reduced depth
/// of the liquidity evidence, all quote amounts.
#[must_use]
pub fn book_flow(evidence: &EvidenceSnapshot) -> Frozen<BookFlow> {
    let family = &evidence.liquidity;
    let names = [
        "multi_level_ofi_quote",
        "depth_addition_quote",
        "depth_reduction_quote",
    ];
    Frozen::new(quotes(family, names), family.event_time_us).then(|[net, added, reduced]| {
        Measured::Ready(BookFlow {
            net_quote: net,
            added_quote: added,
            reduced_quote: reduced,
        })
    })
}

/// Input of the `liquidation_imbalance` piece: the observed liquidation
/// notional by order side, quote amounts.
#[must_use]
pub fn liquidated_notional(evidence: &EvidenceSnapshot) -> Frozen<LiquidatedNotional> {
    let family = &evidence.forced_flow;
    let names = [
        "observed_buy_liquidation_quote",
        "observed_sell_liquidation_quote",
    ];
    Frozen::new(quotes(family, names), family.event_time_us).then(|[buy, sell]| {
        Measured::Ready(LiquidatedNotional {
            buy_quote: buy,
            sell_quote: sell,
        })
    })
}

/// The midpoint of the best quotes, quote per base; `None` when a side is
/// empty, a price is not positive and finite, or the book is crossed.
#[must_use]
pub fn midpoint(market: &MarketStateSnapshot) -> Option<f64> {
    let (bid, ask) = (market.bids.first()?.price, market.asks.first()?.price);
    let usable = bid.is_finite() && ask.is_finite() && bid > 0.0 && bid < ask;
    usable.then(|| (bid + ask) / 2.0)
}

/// The displayed depth of `market` as price bands `width_bps` wide around
/// `mid`: asks from the midpoint outward, then bids from the midpoint
/// outward. The resting amount of a band is the sum of `price x base
/// quantity` of its levels, a quote amount.
///
/// One snapshot knows neither how long depth has rested nor what traded
/// or was liquidated at a price, so `persistence` is 1 and both flows are
/// 0: the map built from these bands is a map of DISPLAYED depth only.
#[must_use]
pub fn price_bands(market: &MarketStateSnapshot, mid: f64, width_bps: f64) -> Vec<PriceBand> {
    if !(mid.is_finite() && mid > 0.0 && width_bps > 0.0) {
        return Vec::new();
    }
    let step = mid * width_bps / BPS_PER_UNIT;
    let mut bands = side_bands(&market.asks, mid, step, 1.0);
    bands.extend(side_bands(&market.bids, mid, step, -1.0));
    bands
}

/// Basis points in one whole.
const BPS_PER_UNIT: f64 = 10_000.0;

/// Basis points as a fraction of one.
#[must_use]
pub fn fraction_of_bps(bps: f64) -> f64 {
    bps / BPS_PER_UNIT
}

/// `part` of `whole` in basis points; the one place the host scales to
/// basis points.
#[must_use]
pub fn bps_of(part: f64, whole: f64) -> f64 {
    part / whole * BPS_PER_UNIT
}

/// Bands of one side; `away` is `1` above the midpoint and `-1` below.
fn side_bands(levels: &[BookLevel], mid: f64, step: f64, away: f64) -> Vec<PriceBand> {
    let mut bands: Vec<PriceBand> = Vec::new();
    for level in levels {
        let distance = (level.price - mid) * away;
        let amount = level.price * level.quantity;
        if !(distance >= 0.0 && amount.is_finite() && amount >= 0.0) {
            continue;
        }
        let index = (distance / step).floor();
        let (inner, outer) = (mid + away * index * step, mid + away * (index + 1.0) * step);
        let (low_price, high_price) = (inner.min(outer), inner.max(outer));
        match bands.last_mut() {
            Some(band) if band.low_price == low_price => band.resting_quote += amount,
            _ => bands.push(PriceBand {
                low_price,
                high_price,
                resting_quote: amount,
                persistence: 1.0,
                traded_quote: 0.0,
                liquidated_quote: 0.0,
                ..PriceBand::default()
            }),
        }
    }
    bands
}

/// The best quotes and displayed depth of a valid, uncrossed book.
pub(crate) fn levels(market: &MarketStateSnapshot) -> Option<(BestQuote, BookLevels)> {
    if market.validity != BookValidity::Valid {
        return None;
    }
    let mid = midpoint(market)?;
    let (bid, ask) = (market.bids.first()?, market.asks.first()?);
    let depth = |side: &[v2_runtime_core::BookLevel]| side.iter().map(|level| level.quantity).sum();
    let quote = BestQuote {
        bid_price: bid.price,
        bid_quantity: bid.quantity,
        ask_price: ask.price,
        ask_quantity: ask.quantity,
    };
    let book = BookLevels {
        mid,
        spread_bps: bps_of(ask.price - bid.price, mid),
        bid_depth_base: depth(&market.bids),
        ask_depth_base: depth(&market.asks),
    };
    Some((quote, book))
}
