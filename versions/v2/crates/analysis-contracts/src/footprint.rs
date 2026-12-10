//! Requested retained bytes, excluding the already-counted complete Settings.
use crate::*;
use std::mem::size_of;
fn vector<T>(v: &Vec<T>) -> usize {
    v.capacity() * size_of::<T>()
}
pub fn identity_heap(v: &BookIdentity) -> usize {
    v.route.capacity() + v.instrument.capacity()
}
pub fn market_lease_bytes(m: &v2_runtime_core::MarketStateSnapshot) -> usize {
    size_of::<v2_runtime_core::MarketStateSnapshot>()
        + 16
        + m.symbol.capacity()
        + m.loss_reason.as_ref().map_or(0, String::capacity)
        + m.bids.len() * size_of::<v2_runtime_core::BookLevel>()
        + m.asks.len() * size_of::<v2_runtime_core::BookLevel>()
        + m.exact_bids.len() * size_of::<v2_runtime_core::ExactBookLevel>()
        + m.exact_asks.len() * size_of::<v2_runtime_core::ExactBookLevel>()
        + 64
}
impl BookAnalysisSnapshot {
    pub fn requested_owned_bytes(&self) -> usize {
        size_of::<Self>()
            + 16
            + vector(&self.profile.bids)
            + vector(&self.profile.asks)
            + vector(&self.imbalance.bands)
            + vector(&self.imbalance.cumulative)
            + vector(&self.structure.bids)
            + vector(&self.structure.asks)
            + vector(&self.persistence.anchors)
            + vector(&self.recovery.bids)
            + vector(&self.recovery.asks)
            + [
                &self.identity,
                &self.profile.identity,
                &self.imbalance.identity,
                &self.structure.identity,
                &self.persistence.identity,
                &self.recovery.identity,
                &self.recovery.anchor,
            ]
            .into_iter()
            .map(identity_heap)
            .sum::<usize>()
            + self.recovery.previous.as_ref().map_or(0, identity_heap)
    }
}
