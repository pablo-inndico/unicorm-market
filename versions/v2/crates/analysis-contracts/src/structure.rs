use crate::{BookIdentity, Reading};
use v2_runtime_core::PriceTicks;
use v2_runtime_core::{BasisPoints, PriceQuotePerBase, QuoteAmount, Ratio};

/// Largest visible aggregate price level; not an individual order or a wall.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LargestLevel {
    pub price_ticks: PriceTicks,
    pub price: PriceQuotePerBase,
    pub quote: QuoteAmount,
    pub share: Ratio,
}
/// Spacing between occupied levels, with actual missing grid-tick count.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct InteriorGap {
    pub inner_price: PriceQuotePerBase,
    pub outer_price: PriceQuotePerBase,
    pub spacing_bps: BasisPoints,
    pub empty_ticks: u64,
}
/// Complete band structure; empty and unsupported are separate reasons.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BandStructure {
    pub largest_level: Reading<LargestLevel>,
    pub interior_gap: Reading<InteriorGap>,
}
/// Structure formula v1, selected from the single shared profile traversal.
#[derive(Clone, Debug, PartialEq)]
pub struct BookStructureSnapshot {
    pub identity: BookIdentity,
    pub formula_version: u16,
    pub bids: Vec<BandStructure>,
    pub asks: Vec<BandStructure>,
}
