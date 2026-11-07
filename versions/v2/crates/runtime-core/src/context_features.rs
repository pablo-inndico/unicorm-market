use std::collections::VecDeque;

use crate::{
    BasisPoints, BookValidity, DurationMicros, MarketStateSnapshot, PriceQuotePerBase, Ratio,
    coverage_bps, relative_change_bps, spread_bps,
};

const CAPACITY_SAFETY_PERCENT: usize = 10;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ContextFeatures {
    pub window_us: DurationMicros,
    pub observations: u64,
    pub expected_samples: u64,
    pub missing_samples: u64,
    pub sample_coverage_bps: u64,
    pub covered_duration_us: DurationMicros,
    pub latest_source_age_us: DurationMicros,
    pub coverage_bps: u64,
    pub ready: bool,
    pub valid_book: bool,
    pub mid_price: Option<PriceQuotePerBase>,
    pub microprice: Option<PriceQuotePerBase>,
    pub spread_bps: Option<BasisPoints>,
    pub depth_imbalance: Option<Ratio>,
    pub realized_volatility_bps: Option<BasisPoints>,
}

impl ContextFeatures {
    pub(crate) fn unavailable(window_us: DurationMicros) -> Self {
        Self {
            window_us,
            observations: 0,
            expected_samples: 0,
            missing_samples: 0,
            sample_coverage_bps: 0,
            covered_duration_us: 0,
            latest_source_age_us: 0,
            coverage_bps: 0,
            ready: false,
            valid_book: false,
            mid_price: None,
            microprice: None,
            spread_bps: None,
            depth_imbalance: None,
            realized_volatility_bps: None,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Point {
    pub at_us: u64,
    pub sample_index: u64,
    pub source_age_us: u64,
    pub mid_price: PriceQuotePerBase,
    pub spread_bps: BasisPoints,
    pub microprice: PriceQuotePerBase,
    pub depth_imbalance: Ratio,
    pub return_bps: BasisPoints,
    pub valid_book: bool,
}

pub(crate) struct RollingContext {
    window_us: DurationMicros,
    capacity: usize,
    pub points: VecDeque<Point>,
    pub previous_mid: Option<PriceQuotePerBase>,
}

impl RollingContext {
    pub(crate) fn new(window_us: DurationMicros, cadence_us: DurationMicros) -> Self {
        let required = window_us.div_ceil(cadence_us.max(1)).saturating_add(1) as usize;
        let safety = required
            .saturating_mul(CAPACITY_SAFETY_PERCENT)
            .div_ceil(100);
        let capacity = required.saturating_add(safety).max(2);
        Self {
            window_us,
            capacity,
            points: VecDeque::with_capacity(capacity),
            previous_mid: None,
        }
    }

    pub(crate) fn push(&mut self, point: Point) {
        self.points.push_back(point);
        let cutoff = point.at_us.saturating_sub(self.window_us);
        while self.points.front().is_some_and(|old| old.at_us < cutoff) {
            self.points.pop_front();
        }
        while self.points.len() > self.capacity {
            self.points.pop_front();
        }
        self.previous_mid = Some(point.mid_price);
    }

    pub(crate) fn features(&self) -> ContextFeatures {
        let Some(last) = self.points.back().copied() else {
            return ContextFeatures::unavailable(self.window_us);
        };
        let first = self.points.front().copied().unwrap_or(last);
        let span_us = last.at_us.saturating_sub(first.at_us);
        let temporal_coverage_bps =
            coverage_bps(span_us, self.window_us).expect("rolling context window must be non-zero");
        let realized_variance = self
            .points
            .iter()
            .map(|point| point.return_bps * point.return_bps)
            .sum::<f64>();
        let count = self.points.len() as u64;
        let expected_samples = last
            .sample_index
            .saturating_sub(first.sample_index)
            .saturating_add(1);
        let missing_samples = expected_samples.saturating_sub(count);
        let sample_coverage_bps = coverage_bps(count, expected_samples.max(1))
            .expect("sample count denominator is positive");
        ContextFeatures {
            window_us: self.window_us,
            observations: count,
            expected_samples,
            missing_samples,
            sample_coverage_bps,
            covered_duration_us: span_us,
            latest_source_age_us: last.source_age_us,
            coverage_bps: temporal_coverage_bps,
            ready: temporal_coverage_bps >= 9_000
                && sample_coverage_bps >= 9_000
                && count >= 2
                && last.valid_book,
            valid_book: last.valid_book,
            mid_price: Some(last.mid_price),
            microprice: Some(last.microprice),
            spread_bps: Some(last.spread_bps),
            depth_imbalance: Some(last.depth_imbalance),
            realized_volatility_bps: Some(realized_variance.sqrt()),
        }
    }
}

pub(crate) fn point_from_market(
    at_us: u64,
    sample_index: u64,
    market: &MarketStateSnapshot,
    fallback_price: Option<f64>,
    previous_mid: Option<f64>,
    source_age_us: u64,
) -> Option<Point> {
    let bid = market.bids.first().copied();
    let ask = market.asks.first().copied();
    let mid_price = match (bid, ask, fallback_price) {
        (Some(bid), Some(ask), _) if ask.price > bid.price => (bid.price + ask.price) / 2.0,
        (_, _, Some(price)) if price.is_finite() && price > 0.0 => price,
        _ => return None,
    };
    let (spread_bps, microprice) = match (bid, ask) {
        (Some(bid), Some(ask)) if ask.price > bid.price => {
            let spread_bps = spread_bps(bid.price, ask.price).ok()?;
            let quantity = bid.quantity + ask.quantity;
            let microprice = if quantity > 0.0 {
                (ask.price * bid.quantity + bid.price * ask.quantity) / quantity
            } else {
                mid_price
            };
            (spread_bps, microprice)
        }
        _ => (0.0, mid_price),
    };
    let bid_depth = market
        .bids
        .iter()
        .map(|level| level.price * level.quantity)
        .sum::<f64>();
    let ask_depth = market
        .asks
        .iter()
        .map(|level| level.price * level.quantity)
        .sum::<f64>();
    let total_depth = bid_depth + ask_depth;
    let depth_imbalance = if total_depth > 0.0 {
        (bid_depth - ask_depth) / total_depth
    } else {
        0.0
    };
    let return_bps = previous_mid
        .and_then(|previous| relative_change_bps(mid_price, previous).ok())
        .unwrap_or(0.0);
    Some(Point {
        at_us,
        sample_index,
        source_age_us,
        mid_price,
        spread_bps,
        microprice,
        depth_imbalance,
        return_bps,
        valid_book: market.validity == BookValidity::Valid,
    })
}
