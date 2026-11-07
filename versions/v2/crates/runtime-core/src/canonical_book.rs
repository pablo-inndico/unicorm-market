use std::{collections::BTreeMap, sync::Arc};

use crate::{
    BookApplyOutcome, BookDepth, BookLevel, BookValidity, DepthDelta, DepthSnapshot,
    ExactBookLevel, InstrumentGrid, PriceTicks, QuantityLots,
    canonical_book_support::{
        apply_exact_updates, checksum, coverage, deep_depleted, is_crossed, normalize_side,
        normalize_updates, normalize_view_levels, rank_exact_levels, rollback, trim_canonical,
        trim_canonical_with_undo,
    },
};

pub const CANONICAL_BOOK_LEVELS: usize = 1_000;
pub const CANONICAL_BOOK_POLICY_VERSION: u16 = 1;

/// One bounded exact local book. View depth never changes canonical retention.
pub struct LocalOrderBook {
    pub(crate) symbol: String,
    view_depth: BookDepth,
    grid: InstrumentGrid,
    bids: BTreeMap<PriceTicks, QuantityLots>,
    asks: BTreeMap<PriceTicks, QuantityLots>,
    cached_bids: Arc<[BookLevel]>,
    cached_asks: Arc<[BookLevel]>,
    cached_exact_bids: Arc<[ExactBookLevel]>,
    cached_exact_asks: Arc<[ExactBookLevel]>,
    source_generation: u64,
    first_update_id: u64,
    last_update_id: Option<u64>,
    previous_final_update_id: Option<u64>,
    last_exchange_time_us: u64,
    last_receive_time_us: u64,
    validity: BookValidity,
    gap_count: u64,
    update_count: u64,
    loss_reason: Option<String>,
    snapshot_bid_levels: usize,
    snapshot_ask_levels: usize,
}

impl LocalOrderBook {
    #[must_use]
    pub fn new(symbol: impl Into<String>, view_depth: BookDepth) -> Self {
        Self {
            symbol: symbol.into(),
            view_depth,
            grid: InstrumentGrid::decimal_atoms(),
            bids: BTreeMap::new(),
            asks: BTreeMap::new(),
            cached_bids: Arc::from([]),
            cached_asks: Arc::from([]),
            cached_exact_bids: Arc::from([]),
            cached_exact_asks: Arc::from([]),
            source_generation: 0,
            first_update_id: 0,
            last_update_id: None,
            previous_final_update_id: None,
            last_exchange_time_us: 0,
            last_receive_time_us: 0,
            validity: BookValidity::Unavailable,
            gap_count: 0,
            update_count: 0,
            loss_reason: Some("waiting for source snapshot".to_owned()),
            snapshot_bid_levels: 0,
            snapshot_ask_levels: 0,
        }
    }

    pub fn set_view_depth(&mut self, view_depth: BookDepth) -> bool {
        if self.view_depth == view_depth {
            return false;
        }
        self.view_depth = view_depth;
        true
    }

    pub fn apply_snapshot(
        &mut self,
        update_id: u64,
        bids: Vec<BookLevel>,
        asks: Vec<BookLevel>,
        exchange_time_us: u64,
    ) -> BookApplyOutcome {
        let Some(bids) = normalize_view_levels(self.grid, &bids) else {
            self.invalidate(BookValidity::Unavailable, "invalid bid grid");
            return BookApplyOutcome::Unavailable;
        };
        let Some(asks) = normalize_view_levels(self.grid, &asks) else {
            self.invalidate(BookValidity::Unavailable, "invalid ask grid");
            return BookApplyOutcome::Unavailable;
        };
        self.apply_snapshot_event(&DepthSnapshot {
            symbol: self.symbol.clone(),
            last_update_id: update_id,
            bids,
            asks,
            exchange_time_us,
            received_time_us: exchange_time_us,
            source_generation: self.source_generation.saturating_add(1).max(1),
            grid: self.grid,
        })
    }

    pub fn apply_snapshot_event(&mut self, snapshot: &DepthSnapshot) -> BookApplyOutcome {
        if snapshot.symbol != self.symbol
            || snapshot.last_update_id == 0
            || snapshot.source_generation == 0
            || snapshot.source_generation <= self.source_generation
            || snapshot.grid.validate().is_err()
        {
            return BookApplyOutcome::Unavailable;
        }
        let Ok(bids) = normalize_side(&snapshot.bids) else {
            self.invalidate(BookValidity::Unavailable, "invalid bid grid");
            return BookApplyOutcome::Unavailable;
        };
        let Ok(asks) = normalize_side(&snapshot.asks) else {
            self.invalidate(BookValidity::Unavailable, "invalid ask grid");
            return BookApplyOutcome::Unavailable;
        };
        if is_crossed(&bids, &asks) {
            self.invalidate(BookValidity::Unavailable, "crossed snapshot");
            return BookApplyOutcome::Unavailable;
        }
        self.grid = snapshot.grid;
        self.bids = bids;
        self.asks = asks;
        trim_canonical(&mut self.bids, false);
        trim_canonical(&mut self.asks, true);
        self.snapshot_bid_levels = self.bids.len();
        self.snapshot_ask_levels = self.asks.len();
        self.refresh_cache();
        self.source_generation = snapshot.source_generation;
        self.first_update_id = snapshot.last_update_id;
        self.last_update_id = Some(snapshot.last_update_id);
        self.previous_final_update_id = None;
        self.last_exchange_time_us = snapshot.exchange_time_us;
        self.last_receive_time_us = snapshot.received_time_us;
        self.validity = BookValidity::Valid;
        self.loss_reason = None;
        self.update_count = self.update_count.saturating_add(1);
        BookApplyOutcome::Applied
    }

    pub fn apply_delta(&mut self, delta: &DepthDelta) -> BookApplyOutcome {
        if delta.symbol != self.symbol || delta.first_update_id == 0 {
            self.invalidate(BookValidity::Unavailable, "invalid delta identity");
            return BookApplyOutcome::Unavailable;
        }
        if delta.source_generation != self.source_generation {
            return BookApplyOutcome::Unavailable;
        }
        if self.validity != BookValidity::Valid {
            return BookApplyOutcome::Unavailable;
        }
        let Some(last) = self.last_update_id else {
            self.invalidate(BookValidity::Unavailable, "delta before snapshot");
            return BookApplyOutcome::Unavailable;
        };
        let awaiting_snapshot_overlap = self.previous_final_update_id.is_none();
        if delta.final_update_id < last
            || (!awaiting_snapshot_overlap && delta.final_update_id == last)
        {
            return BookApplyOutcome::Stale;
        }
        let sequence_admitted = if awaiting_snapshot_overlap {
            delta.first_update_id <= last && delta.final_update_id >= last
        } else {
            delta.final_update_id > last && delta.previous_final_update_id == Some(last)
        };
        if !sequence_admitted {
            self.gap_count = self.gap_count.saturating_add(1);
            self.invalidate(BookValidity::GapDetected, "U/u/pu continuity failure");
            return BookApplyOutcome::GapDetected;
        }
        if delta.grid != self.grid {
            self.invalidate(BookValidity::Unavailable, "instrument grid changed");
            return BookApplyOutcome::Unavailable;
        }

        let Ok(bid_updates) = normalize_updates(&delta.bids) else {
            self.invalidate(BookValidity::Unavailable, "off-grid depth update");
            return BookApplyOutcome::Unavailable;
        };
        let Ok(ask_updates) = normalize_updates(&delta.asks) else {
            self.invalidate(BookValidity::Unavailable, "off-grid depth update");
            return BookApplyOutcome::Unavailable;
        };
        let mut bid_undo = BTreeMap::new();
        let mut ask_undo = BTreeMap::new();
        apply_exact_updates(&mut self.bids, &bid_updates, &mut bid_undo);
        apply_exact_updates(&mut self.asks, &ask_updates, &mut ask_undo);
        trim_canonical_with_undo(&mut self.bids, false, &mut bid_undo);
        trim_canonical_with_undo(&mut self.asks, true, &mut ask_undo);
        if is_crossed(&self.bids, &self.asks) {
            rollback(&mut self.bids, bid_undo);
            rollback(&mut self.asks, ask_undo);
            self.invalidate(BookValidity::Unavailable, "crossed delta");
            return BookApplyOutcome::Unavailable;
        }
        self.refresh_cache();
        self.first_update_id = delta.first_update_id;
        self.previous_final_update_id = delta.previous_final_update_id;
        self.last_update_id = Some(delta.final_update_id);
        self.last_exchange_time_us = delta.exchange_time_us;
        self.last_receive_time_us = delta.received_time_us;
        self.update_count = self.update_count.saturating_add(1);
        BookApplyOutcome::Applied
    }

    pub fn mark_stale(&mut self) -> bool {
        if self.validity == BookValidity::Valid {
            self.validity = BookValidity::Stale;
            self.loss_reason = Some("freshness budget exceeded".to_owned());
            return true;
        }
        false
    }

    /// Invalidates the active source generation after an upstream depth loss.
    /// Only a snapshot from a strictly newer generation may restore authority.
    pub fn invalidate_active_generation(&mut self, reason: &str) -> bool {
        if self.source_generation == 0
            || !matches!(self.validity, BookValidity::Valid | BookValidity::Stale)
        {
            return false;
        }
        self.gap_count = self.gap_count.saturating_add(1);
        self.invalidate(BookValidity::GapDetected, reason);
        true
    }

    #[must_use]
    pub fn snapshot(&self) -> crate::MarketStateSnapshot {
        let requested = self.view_depth.levels();
        crate::MarketStateSnapshot {
            symbol: self.symbol.clone(),
            depth: self.view_depth,
            validity: self.validity,
            source_generation: self.source_generation,
            first_update_id: self.first_update_id,
            last_update_id: self.last_update_id.unwrap_or_default(),
            previous_final_update_id: self.previous_final_update_id,
            last_exchange_time_us: self.last_exchange_time_us,
            last_receive_time_us: self.last_receive_time_us,
            bids: Arc::clone(&self.cached_bids),
            asks: Arc::clone(&self.cached_asks),
            exact_bids: Arc::clone(&self.cached_exact_bids),
            exact_asks: Arc::clone(&self.cached_exact_asks),
            retained_bid_levels: self.bids.len(),
            retained_ask_levels: self.asks.len(),
            requested_view_levels: requested,
            bid_view_coverage_bps: coverage(self.bids.len(), requested),
            ask_view_coverage_bps: coverage(self.asks.len(), requested),
            canonical_depth_limit: CANONICAL_BOOK_LEVELS,
            canonical_policy_version: CANONICAL_BOOK_POLICY_VERSION,
            grid: self.grid,
            checksum: checksum(&self.bids, &self.asks),
            gap_count: self.gap_count,
            update_count: self.update_count,
            loss_reason: self.loss_reason.clone(),
            deep_refresh_required: deep_depleted(self.snapshot_bid_levels, self.bids.len())
                || deep_depleted(self.snapshot_ask_levels, self.asks.len()),
        }
    }

    #[must_use]
    pub fn validity(&self) -> BookValidity {
        self.validity
    }

    #[must_use]
    pub fn last_receive_time_us(&self) -> u64 {
        self.last_receive_time_us
    }

    fn invalidate(&mut self, validity: BookValidity, reason: &str) {
        self.validity = validity;
        self.loss_reason = Some(reason.to_owned());
    }

    fn refresh_cache(&mut self) {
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
    }
}
