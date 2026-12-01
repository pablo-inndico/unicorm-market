//! Physical socket knowledge is separate from successful trade/point admission.
use crate::observation_pipeline::ingress::currency_fence::CurrencyFence;
use std::sync::atomic::{AtomicU64, Ordering};
use v2_market_observation::{IdentityProvenance, MarketFamily, SourceIdentity};

#[derive(Default)]
pub(crate) struct MarketEpochs {
    rows: [AtomicU64; 2],
    fence: CurrencyFence,
}
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) struct MarketRead(pub(crate) [u64; 2]);
fn slot(family: MarketFamily) -> Option<usize> {
    match family {
        MarketFamily::UsdM => Some(0),
        MarketFamily::CoinM => Some(1),
        MarketFamily::Spot => None,
    }
}
impl MarketEpochs {
    pub fn known(&self, family: MarketFamily) -> Option<u64> {
        Some(self.rows[slot(family)?].load(Ordering::SeqCst))
    }
    pub fn observe(&self, family: MarketFamily, epoch: u64) -> bool {
        let Some(index) = slot(family) else {
            return false;
        };
        if epoch == 0 {
            return false;
        }
        let row = &self.rows[index];
        let current = row.load(Ordering::SeqCst);
        if current >= epoch {
            return current == epoch;
        }
        let _write = self.fence.begin();
        row.fetch_max(epoch, Ordering::SeqCst);
        row.load(Ordering::SeqCst) == epoch
    }
    pub fn snapshot_with<T>(&self, read: impl FnOnce() -> T) -> (Option<MarketRead>, T) {
        let (coherent, (value, result)) = self.fence.read_with(|| {
            (
                MarketRead(std::array::from_fn(|i| self.rows[i].load(Ordering::SeqCst))),
                read(),
            )
        });
        (coherent.then_some(value), result)
    }
}
impl MarketRead {
    pub fn known(self, family: MarketFamily) -> Option<u64> {
        Some(self.0[slot(family)?])
    }
    pub fn allows(self, source: SourceIdentity) -> bool {
        if source.provenance == IdentityProvenance::CompatibilityRoute {
            return true;
        }
        self.known(source.market_family)
            .is_none_or(|epoch| epoch == 0 || epoch == source.source_generation)
    }
}

#[cfg(test)]
#[path = "physical_spec.rs"]
mod spec;
