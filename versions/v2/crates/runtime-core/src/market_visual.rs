use std::collections::VecDeque;

use crate::{
    BaseQuantity, BasisPoints, BookLevel, BookValidity, ContextSnapshot, DurationMicros,
    MarketObservationKind, MarketObservationSnapshot, MarketStateSnapshot, PriceQuotePerBase,
    QuoteAmount, Ratio, relative_change_bps,
};

pub const MARKET_VISUAL_SCHEMA_VERSION: u32 = 1;
const MIN_SAMPLE_INTERVAL_US: u64 = 250_000;
const MAX_SERIES_POINTS: usize = 512;

/// One coalesced observed market price owned by the headless runtime.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MarketPricePoint {
    pub timestamp_us: u64,
    pub price: PriceQuotePerBase,
}

/// One bounded order-book row with runtime-calculated cumulative quote depth.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MarketVisualLevel {
    pub price: PriceQuotePerBase,
    pub quantity: BaseQuantity,
    pub cumulative_quote: QuoteAmount,
}

/// Versioned read model for market visualization. It has no trading authority.
#[derive(Clone, Debug, PartialEq)]
pub struct MarketVisualSnapshot {
    pub schema_version: u32,
    pub revision: u64,
    pub source_timestamp_us: u64,
    pub source: String,
    pub source_age_us: u64,
    pub reason: String,
    pub book_validity: BookValidity,
    pub last_sequence: u64,
    pub reference_window_us: DurationMicros,
    pub last_trade_price: Option<PriceQuotePerBase>,
    pub mark_price: Option<PriceQuotePerBase>,
    pub mid_price: Option<PriceQuotePerBase>,
    pub microprice: Option<PriceQuotePerBase>,
    pub price_change_bps: Option<BasisPoints>,
    pub spread_bps: Option<BasisPoints>,
    pub depth_imbalance: Option<Ratio>,
    pub realized_volatility_bps: Option<BasisPoints>,
    pub bids: Vec<MarketVisualLevel>,
    pub asks: Vec<MarketVisualLevel>,
    pub price_series: Vec<MarketPricePoint>,
}

impl MarketVisualSnapshot {
    #[must_use]
    pub fn unavailable(reference_window_us: DurationMicros) -> Self {
        Self {
            schema_version: MARKET_VISUAL_SCHEMA_VERSION,
            revision: 0,
            source_timestamp_us: 0,
            source: "not started".to_owned(),
            source_age_us: 0,
            reason: "market visualization unavailable".to_owned(),
            book_validity: BookValidity::Unavailable,
            last_sequence: 0,
            reference_window_us,
            last_trade_price: None,
            mark_price: None,
            mid_price: None,
            microprice: None,
            price_change_bps: None,
            spread_bps: None,
            depth_imbalance: None,
            realized_volatility_bps: None,
            bids: Vec::new(),
            asks: Vec::new(),
            price_series: Vec::new(),
        }
    }
}

/// Bounded projector that coalesces raw market updates to a human-rate series.
pub struct MarketVisualProjector {
    snapshot: MarketVisualSnapshot,
    price_series: VecDeque<MarketPricePoint>,
    sample_interval_us: u64,
    max_points: usize,
    visible_depth: usize,
}

impl MarketVisualProjector {
    #[must_use]
    pub fn new(reference_window_us: DurationMicros, visible_depth: usize) -> Self {
        let window_us = reference_window_us;
        let sample_interval_us = MIN_SAMPLE_INTERVAL_US
            .max(window_us.saturating_add(MAX_SERIES_POINTS as u64 - 1) / MAX_SERIES_POINTS as u64);
        let max_points = ((window_us / sample_interval_us) as usize)
            .saturating_add(1)
            .clamp(2, MAX_SERIES_POINTS);
        Self {
            snapshot: MarketVisualSnapshot::unavailable(reference_window_us),
            price_series: VecDeque::with_capacity(max_points),
            sample_interval_us,
            max_points,
            visible_depth: visible_depth.min(20),
        }
    }

    pub fn update(
        &mut self,
        at_us: u64,
        source_timestamp_us: u64,
        market: &MarketStateSnapshot,
        last_trade_price: Option<f64>,
        mark_price: Option<f64>,
        context: &ContextSnapshot,
    ) {
        self.snapshot.revision = self.snapshot.revision.saturating_add(1);
        self.snapshot.source_timestamp_us = source_timestamp_us;
        self.snapshot.book_validity = market.validity;
        self.snapshot.last_sequence = market.last_update_id;
        self.snapshot.last_trade_price = last_trade_price;
        self.snapshot.mark_price = mark_price;
        self.snapshot.mid_price = context.fast.mid_price;
        self.snapshot.microprice = context.fast.microprice;
        self.snapshot.spread_bps = context.fast.spread_bps;
        self.snapshot.depth_imbalance = context.fast.depth_imbalance;
        self.snapshot.realized_volatility_bps = context.fast.realized_volatility_bps;
        self.snapshot.bids = cumulative_levels(&market.bids, self.visible_depth);
        self.snapshot.asks = cumulative_levels(&market.asks, self.visible_depth);

        if let Some(price) = valid_price(last_trade_price.or(mark_price).or(context.fast.mid_price))
        {
            self.push_price(at_us, price);
        }
        self.snapshot.price_change_bps = referenced_change(&self.price_series);
    }

    pub fn apply_observation(&mut self, observation: &MarketObservationSnapshot) {
        if self.snapshot.reference_window_us != observation.reference_window_us
            || self.visible_depth != observation.visible_depth.min(20)
        {
            *self = Self::new(observation.reference_window_us, observation.visible_depth);
        }
        match observation.kind {
            MarketObservationKind::Event | MarketObservationKind::Cadence => self.update(
                observation.observed_at_us,
                observation.source_timestamp_us,
                &observation.market,
                observation.last_trade_price,
                observation.mark_price,
                &observation.context,
            ),
            MarketObservationKind::AuthorityRefresh => {
                self.refresh_authority(&observation.market, &observation.context);
            }
        }
    }

    pub fn refresh_authority(&mut self, market: &MarketStateSnapshot, context: &ContextSnapshot) {
        self.snapshot.book_validity = market.validity;
        self.snapshot.last_sequence = market.last_update_id;
        self.snapshot.mid_price = context.fast.mid_price;
        self.snapshot.microprice = context.fast.microprice;
        self.snapshot.spread_bps = context.fast.spread_bps;
        self.snapshot.depth_imbalance = context.fast.depth_imbalance;
        self.snapshot.realized_volatility_bps = context.fast.realized_volatility_bps;
        self.snapshot.bids = cumulative_levels(&market.bids, self.visible_depth);
        self.snapshot.asks = cumulative_levels(&market.asks, self.visible_depth);
    }

    #[must_use]
    pub fn snapshot(&self) -> MarketVisualSnapshot {
        let mut snapshot = self.snapshot.clone();
        snapshot.price_series = self.price_series.iter().copied().collect();
        snapshot
    }

    fn push_price(&mut self, at_us: u64, price: f64) {
        let bucket = at_us / self.sample_interval_us;
        if self
            .price_series
            .back()
            .is_some_and(|point| point.timestamp_us / self.sample_interval_us == bucket)
        {
            if let Some(point) = self.price_series.back_mut() {
                point.price = price;
            }
        } else {
            self.price_series.push_back(MarketPricePoint {
                timestamp_us: bucket.saturating_mul(self.sample_interval_us),
                price,
            });
        }
        let cutoff = at_us.saturating_sub(self.snapshot.reference_window_us);
        while self
            .price_series
            .front()
            .is_some_and(|point| point.timestamp_us < cutoff)
        {
            self.price_series.pop_front();
        }
        while self.price_series.len() > self.max_points {
            self.price_series.pop_front();
        }
    }
}

fn valid_price(price: Option<f64>) -> Option<f64> {
    price.filter(|value| value.is_finite() && *value > 0.0)
}

fn cumulative_levels(levels: &[BookLevel], limit: usize) -> Vec<MarketVisualLevel> {
    let mut cumulative_quote = 0.0;
    levels
        .iter()
        .take(limit)
        .map(|level| {
            cumulative_quote += level.price * level.quantity;
            MarketVisualLevel {
                price: level.price,
                quantity: level.quantity,
                cumulative_quote,
            }
        })
        .collect()
}

fn referenced_change(points: &VecDeque<MarketPricePoint>) -> Option<f64> {
    let first = points.front()?.price;
    let last = points.back()?.price;
    (points.len() >= 2)
        .then(|| relative_change_bps(last, first).ok())
        .flatten()
}

#[cfg(test)]
#[path = "market_visual_spec.rs"]
mod spec;
