//! Fixed control metadata. Readers never acquire a resource held by admission.
use super::currency_fence::{CurrencyFence, FenceWrite};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
mod namespace;
pub(crate) mod physical;
pub(crate) use namespace::TradeNamespace;
#[cfg(test)]
mod fence_spec;
#[cfg(test)]
mod spec;

#[derive(Default)]
struct Counter {
    admitted: AtomicU64,
    lost: AtomicU64,
}
#[derive(Default)]
pub(crate) struct TradeCurrency {
    pub(super) market: physical::MarketEpochs,
    rows: [Counter; 8],
    fence: CurrencyFence,
    unknown_loss: AtomicBool,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct TradeCurrencySnapshot {
    pub(crate) market: Option<physical::MarketRead>,
    rows: [(u64, u64); 8],
    unknown_loss: bool,
}

pub(crate) struct CurrencyWrite<'a> {
    currency: &'a TradeCurrency,
    _fence: FenceWrite<'a>,
}
impl TradeCurrency {
    pub(crate) fn begin(&self) -> CurrencyWrite<'_> {
        CurrencyWrite {
            currency: self,
            _fence: self.fence.begin(),
        }
    }
    pub(crate) fn can_admit(&self, key: TradeNamespace, generation: u64) -> bool {
        let physical = match key.counter() {
            4 => self.market.known(v2_market_observation::MarketFamily::UsdM),
            7 => self
                .market
                .known(v2_market_observation::MarketFamily::CoinM),
            _ => None,
        };
        generation > 0
            && generation >= self.rows[key.counter()].admitted.load(Ordering::SeqCst)
            && physical.is_none_or(|epoch| epoch == 0 || epoch == generation)
    }
    fn commit(&self, key: TradeNamespace, generation: u64) {
        self.rows[key.counter()]
            .admitted
            .fetch_max(generation, Ordering::SeqCst);
    }
    fn lose(&self, key: TradeNamespace, generation: u64) {
        self.rows[key.counter()]
            .lost
            .fetch_max(generation, Ordering::SeqCst);
    }
    fn lose_unknown(&self) {
        self.unknown_loss.store(true, Ordering::SeqCst);
    }
    #[cfg(test)]
    pub(crate) fn snapshot(&self) -> Option<TradeCurrencySnapshot> {
        self.snapshot_with(|| ()).0
    }
    /// One coherent attempt covers both control rows and consumer metadata.
    /// The callback always runs, even when control is busy or exhausted.
    #[cfg(test)]
    pub(crate) fn snapshot_with<T>(
        &self,
        read: impl FnOnce() -> T,
    ) -> (Option<TradeCurrencySnapshot>, T) {
        let (_, trade, value) = self.snapshot_with_market(read);
        (trade, value)
    }
    /// The physical interval encloses trade rows and telemetry without making
    /// ordinary trade-writer pressure invalidate independent mark metadata.
    pub(crate) fn snapshot_with_market<T>(
        &self,
        read: impl FnOnce() -> T,
    ) -> (
        Option<physical::MarketRead>,
        Option<TradeCurrencySnapshot>,
        T,
    ) {
        let (market, (trade, value)) = self.market.snapshot_with(|| self.snapshot_trade(read));
        (
            market,
            trade.map(|mut value| {
                value.market = market;
                value
            }),
            value,
        )
    }
    fn snapshot_trade<T>(&self, read: impl FnOnce() -> T) -> (Option<TradeCurrencySnapshot>, T) {
        let (coherent, (result, value)) = self.fence.read_with(|| {
            let result = TradeCurrencySnapshot {
                market: None,
                rows: std::array::from_fn(|i| {
                    (
                        self.rows[i].admitted.load(Ordering::SeqCst),
                        self.rows[i].lost.load(Ordering::SeqCst),
                    )
                }),
                unknown_loss: self.unknown_loss.load(Ordering::SeqCst),
            };
            let value = read();
            (result, value)
        });
        (coherent.then_some(result), value)
    }
}
impl CurrencyWrite<'_> {
    pub(crate) fn commit(&self, key: TradeNamespace, generation: u64) {
        self.currency.commit(key, generation);
    }
    pub(crate) fn lose(&self, key: TradeNamespace, generation: u64) {
        self.currency.lose(key, generation);
    }
    pub(crate) fn lose_unknown(&self) {
        self.currency.lose_unknown();
    }
}
impl TradeCurrencySnapshot {
    pub(crate) fn fact_currency(
        self,
        fact: v2_market_observation::TypedObservation,
    ) -> (
        v2_market_observation::PointCurrencyState,
        Option<u64>,
        Option<u64>,
        Option<u64>,
    ) {
        use v2_market_observation::{IdentityProvenance, MarketFamily, PointCurrencyState as S};
        let Some(key) = TradeNamespace::classify(fact) else {
            return (S::ContractMismatch, None, None, None);
        };
        let source = fact.header.sample.source;
        let (admitted, lost) = self.rows[key.counter()];
        let physical = if source.market_family == MarketFamily::Spot
            || source.provenance == IdentityProvenance::CompatibilityRoute
        {
            None
        } else {
            self.market
                .and_then(|read| read.known(source.market_family))
                .filter(|epoch| *epoch > 0)
        };
        let independent = source.market_family == MarketFamily::Spot
            || source.provenance == IdentityProvenance::CompatibilityRoute;
        let state = if !independent && self.market.is_none() {
            S::ControlUnavailable
        } else if !self.transport_allows(source) || source.source_generation != admitted {
            S::EpochChanged
        } else if self.unknown_loss || source.source_generation <= lost {
            S::AdmissionGap
        } else {
            S::Current
        };
        (state, Some(admitted), Some(lost), physical)
    }
    pub(crate) fn loss_for_price_source(
        self,
        source: v2_market_observation::SourceIdentity,
    ) -> bool {
        self.unknown_loss
            || TradeNamespace::price_source(source)
                .is_some_and(|key| self.rows[key.counter()].1 >= source.source_generation)
    }
    pub(crate) fn loss_for_fact(
        self,
        fact: Option<v2_market_observation::TypedObservation>,
    ) -> bool {
        self.unknown_loss
            || fact.is_some_and(|fact| {
                TradeNamespace::classify(fact).is_some_and(|key| {
                    self.rows[key.counter()].1 >= fact.header.sample.source.source_generation
                })
            })
    }
    pub(crate) fn transport_allows(self, source: v2_market_observation::SourceIdentity) -> bool {
        source.market_family == v2_market_observation::MarketFamily::Spot
            || source.provenance == v2_market_observation::IdentityProvenance::CompatibilityRoute
            || self.market.is_some_and(|read| read.allows(source))
    }
    #[cfg(test)]
    pub(crate) fn frontier(self, key: TradeNamespace) -> u64 {
        self.rows[key.counter()].0
    }
    pub(crate) fn clean(self) -> bool {
        !self.unknown_loss
            && self
                .rows
                .iter()
                .all(|&(admitted, lost)| lost == 0 || admitted > lost)
            && [
                (4, v2_market_observation::MarketFamily::UsdM),
                (7, v2_market_observation::MarketFamily::CoinM),
            ]
            .into_iter()
            .all(|(slot, family)| {
                self.rows[slot].0 == 0
                    || self.market.is_some_and(|read| {
                        read.known(family)
                            .is_some_and(|known| known == 0 || known == self.rows[slot].0)
                    })
            })
    }
    pub(crate) fn authorizes_price_source(
        self,
        source: v2_market_observation::SourceIdentity,
    ) -> bool {
        let Some(key) = TradeNamespace::price_source(source) else {
            return false;
        };
        let generation = source.source_generation;
        let (admitted, lost) = self.rows[key.counter()];
        !self.unknown_loss
            && generation > 0
            && generation == admitted
            && generation > lost
            && self.transport_allows(source)
    }
    pub(crate) fn authorizes(self, fact: Option<v2_market_observation::TypedObservation>) -> bool {
        let Some(fact) = fact else {
            return false;
        };
        let Some(key) = TradeNamespace::classify(fact) else {
            return false;
        };
        let source = fact.header.sample.source;
        let generation = source.source_generation;
        let (admitted, lost) = self.rows[key.counter()];
        key.is_usdm_rich()
            && !self.unknown_loss
            && generation > 0
            && generation == admitted
            && generation > lost
            && self.transport_allows(source)
    }
}
