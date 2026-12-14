//! Per-leg cost vocabulary. Every cost is counted once, in quote currency.
use v2_runtime_core::{BaseQuantity, BasisPoints, PriceQuotePerBase, QuoteAmount};

/// Declared liquidity role of one execution leg.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LegLiquidity {
    /// Resting order: pays the maker fee, no spread and no depth impact.
    Maker,
    /// Crossing order: pays the taker fee, half the spread and depth impact.
    Taker,
}

/// Provenance of the fee rates. Only `VerifiedAccount` is admissible for V2-11.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FeeProfileSource {
    VerifiedAccount,
    PublishedSchedule,
    SessionConfiguration,
}

/// Maker and taker commission rates in basis points of each leg's own notional.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FeeSchedule {
    pub maker_bps: BasisPoints,
    pub taker_bps: BasisPoints,
    pub source: FeeProfileSource,
}

impl FeeSchedule {
    /// Finite, non-negative, and taker not below maker.
    #[must_use]
    pub fn is_valid(&self) -> bool {
        self.maker_bps.is_finite()
            && self.taker_bps.is_finite()
            && self.maker_bps >= 0.0
            && self.taker_bps >= self.maker_bps
    }
    /// Rate of one leg as a fraction of its notional.
    #[must_use]
    pub fn rate(&self, liquidity: LegLiquidity) -> f64 {
        match liquidity {
            LegLiquidity::Maker => self.maker_bps / 10_000.0,
            LegLiquidity::Taker => self.taker_bps / 10_000.0,
        }
    }
}

/// Depth impact reported by the market-footprint owner for one taker leg.
/// A missing value is never zero.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum DepthImpact {
    Available { quote: QuoteAmount },
    Unavailable,
}

/// One taker leg the footprint owner is asked to price.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ImpactQuery {
    pub quantity: BaseQuantity,
    pub reference_price: PriceQuotePerBase,
    /// True when the leg buys base (long entry, short exit).
    pub buys_base: bool,
}

/// Port of the depth-impact owner. The plan incorporates its value unchanged.
pub trait ImpactSource {
    fn taker_impact(&self, query: ImpactQuery) -> DepthImpact;
}

/// Typed reason a cost cannot be stated. Missing inputs never become zero.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CostUnavailable {
    InvalidFeeSchedule,
    InvalidQuantity,
    InvalidPrice,
    SpreadUnavailable,
    FootprintUnavailable,
    NonFinite,
}

/// One exit leg to be priced.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ExitLeg {
    pub quantity: BaseQuantity,
    pub reference_price: PriceQuotePerBase,
    pub liquidity: LegLiquidity,
    /// Current observed spread; required for taker legs only.
    pub spread_bps: Option<BasisPoints>,
    /// Footprint owner's value for this quantity; required for taker legs only.
    pub impact: DepthImpact,
}

/// Cost of one leg. `total_quote` is exactly the sum of the three components.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LegCost {
    pub liquidity: LegLiquidity,
    pub notional_quote: QuoteAmount,
    pub fee_quote: QuoteAmount,
    pub half_spread_quote: QuoteAmount,
    pub impact_quote: QuoteAmount,
}

impl LegCost {
    #[must_use]
    pub fn total_quote(&self) -> QuoteAmount {
        self.fee_quote + self.half_spread_quote + self.impact_quote
    }
}
