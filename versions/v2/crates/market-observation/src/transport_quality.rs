//! Observed transport epochs are source knowledge, never healthy data or socket state.
use crate::{DataClass, MarketFamily};
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TransportKnowledge {
    Unobserved,
    Observed,
    ControlUnavailable,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct TransportEpochSnapshot {
    pub market_family: MarketFamily,
    pub known_epoch: Option<u64>,
    pub knowledge: TransportKnowledge,
}
/// One coherent source-knowledge projection; Spot, depth and OI REST are separate.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct MarketTransportSnapshot {
    pub schema_version: u32,
    pub data_class: DataClass,
    pub usd_m: TransportEpochSnapshot,
    pub coin_m: TransportEpochSnapshot,
}
impl MarketTransportSnapshot {
    /// None denotes an incoherent control read, not a healthy unobserved socket.
    #[must_use]
    pub fn from_coherent_epochs(epochs: Option<[u64; 2]>) -> Self {
        let row = |index, market_family| {
            let known_epoch = epochs
                .map(|values| values[index])
                .filter(|epoch| *epoch > 0);
            TransportEpochSnapshot {
                market_family,
                known_epoch,
                knowledge: match epochs {
                    None => TransportKnowledge::ControlUnavailable,
                    Some(_) if known_epoch.is_some() => TransportKnowledge::Observed,
                    Some(_) => TransportKnowledge::Unobserved,
                },
            }
        };
        Self {
            schema_version: 1,
            data_class: DataClass::QualityMetadata,
            usd_m: row(0, MarketFamily::UsdM),
            coin_m: row(1, MarketFamily::CoinM),
        }
    }
}
#[cfg(test)]
#[path = "transport_quality_spec.rs"]
mod spec;
