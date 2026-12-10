use crate::{BookIdentity, Reading};
use v2_runtime_core::PriceQuotePerBase;
use v2_runtime_core::PriceTicks;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BookSide {
    Bid,
    Ask,
}
/// Sampling proxy, not an individual-order lifetime or continuous occupancy.
#[derive(Clone, Debug, PartialEq)]
pub struct PricePersistence {
    pub side: BookSide,
    pub price_ticks: PriceTicks,
    pub price: PriceQuotePerBase,
    pub occupancy_proxy: Reading<v2_runtime_core::Ratio>,
    pub temporal_coverage_bps: u16,
    pub longest_sampled_run_us: u64,
    pub current_sampled_run_us: u64,
    pub ready: bool,
}
#[derive(Clone, Debug, PartialEq)]
pub struct PersistenceSnapshot {
    pub identity: BookIdentity,
    pub formula_version: u16,
    pub anchors: Vec<PricePersistence>,
    pub capacity_limited: bool,
}
