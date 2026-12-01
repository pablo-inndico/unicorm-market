//! Reuse the exact book-dependent arrays and checksum until an accepted mutation.
use super::{CANONICAL_BOOK_LEVELS, LocalOrderBook};
use crate::canonical_book_support::{checksum, rank_exact_levels};
impl LocalOrderBook {
    pub(super) fn refresh_cache(&mut self) {
        let bids = rank_exact_levels(&self.bids, false, CANONICAL_BOOK_LEVELS);
        let asks = rank_exact_levels(&self.asks, true, CANONICAL_BOOK_LEVELS);
        self.cached_bids = bids
            .iter()
            .map(|level| self.grid.level(level.price, level.quantity))
            .collect::<Vec<_>>()
            .into();
        self.cached_asks = asks
            .iter()
            .map(|level| self.grid.level(level.price, level.quantity))
            .collect::<Vec<_>>()
            .into();
        self.cached_exact_bids = bids.into();
        self.cached_exact_asks = asks.into();
        self.cached_checksum = checksum(&self.bids, &self.asks);
    }
}
