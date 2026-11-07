use crate::{
    BookDepth, BookLevel, MarketDistanceView, MarketRankView, MarketStateSnapshot, fraction_to_bps,
    relative_change_bps,
};

/// Version of the rank and midpoint-distance projection contract.
pub const MARKET_VIEW_SCHEMA_VERSION: u16 = 1;

impl MarketStateSnapshot {
    #[must_use]
    pub fn rank_view(&self, depth: BookDepth) -> MarketRankView<'_> {
        let requested = depth.levels();
        let bids = &self.bids[..self.bids.len().min(requested)];
        let asks = &self.asks[..self.asks.len().min(requested)];
        let midpoint = midpoint(&self.bids, &self.asks);
        MarketRankView {
            depth,
            sequence: self.last_update_id,
            source_generation: self.source_generation,
            checksum: self.checksum,
            bids,
            asks,
            bid_coverage_bps: rank_coverage(self.bids.len(), requested),
            ask_coverage_bps: rank_coverage(self.asks.len(), requested),
            bid_quote_depth: quote_depth(bids),
            ask_quote_depth: quote_depth(asks),
            bid_max_distance_bps: max_distance(bids, midpoint),
            ask_max_distance_bps: max_distance(asks, midpoint),
        }
    }

    #[must_use]
    pub fn selected_view(&self) -> MarketRankView<'_> {
        self.rank_view(self.depth)
    }

    #[must_use]
    pub fn distance_view(&self, maximum_distance_bps: u32) -> MarketDistanceView<'_> {
        let midpoint = midpoint(&self.bids, &self.asks);
        let maximum = f64::from(maximum_distance_bps);
        let bid_count = prefix_within(&self.bids, midpoint, maximum);
        let ask_count = prefix_within(&self.asks, midpoint, maximum);
        let bids = &self.bids[..bid_count];
        let asks = &self.asks[..ask_count];
        MarketDistanceView {
            maximum_distance_bps,
            sequence: self.last_update_id,
            source_generation: self.source_generation,
            checksum: self.checksum,
            bids,
            asks,
            bid_quote_depth: quote_depth(bids),
            ask_quote_depth: quote_depth(asks),
            bid_coverage_bps: distance_coverage(&self.bids, midpoint, maximum),
            ask_coverage_bps: distance_coverage(&self.asks, midpoint, maximum),
        }
    }
}

fn midpoint(bids: &[BookLevel], asks: &[BookLevel]) -> Option<f64> {
    bids.first()
        .zip(asks.first())
        .map(|(bid, ask)| (bid.price + ask.price) / 2.0)
        .filter(|midpoint| midpoint.is_finite() && *midpoint > 0.0)
}

fn prefix_within(levels: &[BookLevel], midpoint: Option<f64>, maximum_bps: f64) -> usize {
    levels
        .iter()
        .take_while(|level| distance_bps(level.price, midpoint) <= maximum_bps)
        .count()
}

fn quote_depth(levels: &[BookLevel]) -> f64 {
    levels
        .iter()
        .map(|level| level.price * level.quantity)
        .sum()
}

fn max_distance(levels: &[BookLevel], midpoint: Option<f64>) -> f64 {
    levels
        .last()
        .map_or(0.0, |level| distance_bps(level.price, midpoint))
}

fn distance_bps(price: f64, midpoint: Option<f64>) -> f64 {
    midpoint.map_or(f64::INFINITY, |midpoint| {
        relative_change_bps(price, midpoint)
            .map(f64::abs)
            .unwrap_or(f64::INFINITY)
    })
}

fn rank_coverage(observed: usize, requested: usize) -> u16 {
    ((observed.min(requested) as u64 * 10_000) / requested.max(1) as u64) as u16
}

fn distance_coverage(levels: &[BookLevel], midpoint: Option<f64>, maximum_bps: f64) -> u16 {
    if maximum_bps <= 0.0 {
        return u16::from(!levels.is_empty()) * 10_000;
    }
    fraction_to_bps(max_distance(levels, midpoint).min(maximum_bps) / maximum_bps).unwrap_or(0.0)
        as u16
}
