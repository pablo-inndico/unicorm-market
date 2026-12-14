//! Depth-impact owner: cost of sweeping a quantity through one book side.
//!
//! Definition: the extra quote paid, beyond the best price, to fill a taker
//! quantity against resting levels. Formula: `sum_i fill_i x |p_i - p_best|`.
//! The distance from the midpoint to the best price is the half spread and is
//! charged separately, so nothing is counted twice.
//! Source: walk-the-book execution cost (Kyle 1985 depth; Almgren-Chriss
//! temporary impact as its book-level realization).
//! Assumption, stated: a leg priced away from the current best (a stop or a
//! target) reuses the current book shape as offsets from the best price.
use v2_risk_contracts::{DepthImpact, ImpactQuery, ImpactSource};
use v2_runtime_core::BaseQuantity;
pub use v2_runtime_core::BookLevel;

/// Borrowed view of both sides, best level first. Allocation-free.
#[derive(Clone, Copy, Debug)]
pub struct BookDepthImpact<'a> {
    pub bids: &'a [BookLevel],
    pub asks: &'a [BookLevel],
}

struct CachedBook<'a> {
    book: BookDepthImpact<'a>,
    sides: [std::cell::Cell<Option<(BaseQuantity, DepthImpact)>>; 2],
}

impl<'a> BookDepthImpact<'a> {
    /// Shares each side's last fitted quantity across routes on this immutable book.
    /// Canonical impact uses offsets from the best level at every reference price.
    pub fn cached(self) -> impl ImpactSource + 'a {
        CachedBook {
            book: self,
            sides: Default::default(),
        }
    }
}

impl ImpactSource for CachedBook<'_> {
    fn taker_impact(&self, query: ImpactQuery) -> DepthImpact {
        let side = &self.sides[usize::from(query.buys_base)];
        if let Some((quantity, impact)) = side.get()
            && quantity == query.quantity
        {
            return impact;
        }
        let impact = self.book.taker_impact(query);
        side.set(Some((query.quantity, impact)));
        impact
    }
}

#[cfg(test)]
thread_local! { pub(crate) static SWEEPS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) }; }

/// Impact of sweeping `quantity` through `levels` (best first).
/// Unavailable when the side is empty, malformed or too shallow: a missing
/// value is never zero.
pub fn sweep_impact(levels: &[BookLevel], quantity: BaseQuantity) -> DepthImpact {
    #[cfg(test)]
    SWEEPS.set(SWEEPS.get() + 1);
    let valid = |v: f64| v.is_finite() && v > 0.0;
    if !valid(quantity) {
        return DepthImpact::Unavailable;
    }
    let Some(best) = levels.first().map(|level| level.price) else {
        return DepthImpact::Unavailable;
    };
    let mut remaining = quantity;
    let mut impact = 0.0;
    let mut previous_distance = 0.0;
    for level in levels {
        let distance = (level.price - best).abs();
        if !valid(level.price) || !valid(level.quantity) || distance < previous_distance {
            return DepthImpact::Unavailable;
        }
        previous_distance = distance;
        let fill = remaining.min(level.quantity);
        impact += fill * distance;
        remaining -= fill;
        if remaining <= 0.0 {
            return DepthImpact::Available { quote: impact };
        }
    }
    DepthImpact::Unavailable
}

impl ImpactSource for BookDepthImpact<'_> {
    fn taker_impact(&self, query: ImpactQuery) -> DepthImpact {
        // A buyer consumes asks; a seller consumes bids.
        let side = if query.buys_base {
            self.asks
        } else {
            self.bids
        };
        sweep_impact(side, query.quantity)
    }
}
