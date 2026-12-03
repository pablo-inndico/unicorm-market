//! Reuse the exact book-dependent arrays and checksum until an accepted mutation.
use super::{LocalOrderBook, CANONICAL_BOOK_LEVELS};
use crate::canonical_book_support::{checksum, rank_exact_levels};
impl LocalOrderBook {
    /// O(1) authority read, without cloning or retaining the deep arrays.
    pub fn source_state(&self) -> crate::MarketSourceState {
        crate::MarketSourceState {
            validity: self.validity,
            source_generation: self.source_generation,
            sequence: self.last_update_id.unwrap_or_default(),
            received_at_us: self.last_receive_time_us,
            update_count: self.update_count,
            checksum: self.cached_checksum,
        }
    }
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
