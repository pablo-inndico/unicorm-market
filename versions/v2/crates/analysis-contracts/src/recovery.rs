use crate::{BookIdentity, Reading};
use v2_runtime_core::{BasisPoints, QuoteAmount, Ratio};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ObservedChanges {
    pub addition_quote: QuoteAmount,
    pub reduction_quote: QuoteAmount,
    pub net_quote: QuoteAmount,
    pub elapsed_us: u64,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RecoveryState {
    Recovering,
    Recovered,
    Censored,
}
/// Frozen sampled depletion; the bracket does not establish true first passage.
#[derive(Clone, Debug, PartialEq)]
pub struct RecoveryEpisode {
    pub before_quote: QuoteAmount,
    pub drop_quote: QuoteAmount,
    pub triggered_at_us: u64,
    pub progress: Ratio,
    pub state: RecoveryState,
    pub observed_bracket_us: Option<(u64, u64)>,
}
#[derive(Clone, Debug, PartialEq)]
pub struct RecoveryBand {
    pub lower_bps: BasisPoints,
    pub upper_bps: BasisPoints,
    pub changes: Reading<ObservedChanges>,
    pub episode: Option<RecoveryEpisode>,
}
#[derive(Clone, Debug, PartialEq)]
pub struct RecoverySnapshot {
    pub identity: BookIdentity,
    pub anchor: BookIdentity,
    /// Midpoint frozen when the fixed recovery regions were established.
    pub anchor_midpoint: v2_runtime_core::PriceQuotePerBase,
    pub previous: Option<BookIdentity>,
    pub formula_version: u16,
    pub bids: Vec<RecoveryBand>,
    pub asks: Vec<RecoveryBand>,
}
