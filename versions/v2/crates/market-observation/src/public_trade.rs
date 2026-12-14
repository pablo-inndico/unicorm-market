//! Provider trade inputs stay distinct from derived flow metrics and current quality.
use crate::{
    DataClass, IdentityProvenance, LimitationSet, MarketFamily, OBSERVATION_SCHEMA_VERSION,
    ObservationAvailability, ObservationFamily, ObservationPayload, PointCurrencyState,
    PointTimeBasis, SourceRoute, TypedObservation,
};
use v2_runtime_core::DurationMicros;

pub const MAX_PUBLIC_TRADE_INPUTS: usize = 8;
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TradeQuantityUnit {
    BaseAsset,
    ProviderUnverified,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TradeFactError {
    WrongContract,
    InvalidValue,
}
/// Exact normalized provider input. Construction does not certify live currency.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ProviderTradeFact(TypedObservation);
impl TryFrom<TypedObservation> for ProviderTradeFact {
    type Error = TradeFactError;
    fn try_from(value: TypedObservation) -> Result<Self, Self::Error> {
        let h = value.header;
        let source = h.sample.source;
        let rich = matches!(value.payload, ObservationPayload::ExecutedTradeRpi { .. });
        if h.schema_version != OBSERVATION_SCHEMA_VERSION
            || h.data_class != DataClass::DirectMarketEvent
            || h.family != ObservationFamily::ExecutedTrade
            || value.payload.family() != h.family
            || source.source_generation == 0
            || !matches!(
                (source.market_family, source.route),
                (MarketFamily::Spot, SourceRoute::SpotPublicTrade)
                    | (
                        MarketFamily::UsdM | MarketFamily::CoinM,
                        SourceRoute::FuturesPublicTrade
                    )
            )
            || (rich
                && (source.market_family == MarketFamily::Spot
                    || source.provenance == IdentityProvenance::CompatibilityRoute))
        {
            return Err(TradeFactError::WrongContract);
        }
        let (price, quantity, non_rpi) = match value.payload {
            ObservationPayload::ExecutedTrade {
                price,
                total_quantity,
                ..
            } => (price, total_quantity, None),
            ObservationPayload::ExecutedTradeRpi {
                price,
                total_quantity,
                non_rpi_quantity,
                ..
            } => (price, total_quantity, non_rpi_quantity),
            _ => return Err(TradeFactError::WrongContract),
        };
        if !price.is_finite()
            || price <= 0.0
            || !quantity.is_finite()
            || quantity < 0.0
            || non_rpi.is_some_and(|q| !q.is_finite() || q < 0.0 || q > quantity)
        {
            return Err(TradeFactError::InvalidValue);
        }
        Ok(Self(value))
    }
}
impl ProviderTradeFact {
    /// All original normalized fields, including optional non-RPI quantity and limitations.
    #[must_use]
    pub fn observation(&self) -> &TypedObservation {
        &self.0
    }
    /// COIN-M contract amounts are retained without inventing a base-asset conversion.
    #[must_use]
    pub fn quantity_unit(&self) -> TradeQuantityUnit {
        if self.0.header.sample.source.market_family == MarketFamily::CoinM {
            TradeQuantityUnit::ProviderUnverified
        } else {
            TradeQuantityUnit::BaseAsset
        }
    }
}
/// Current interpretation of a retained fact; raw values are never zero-filled on failure.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PublicTradeQuality {
    pub data_class: DataClass,
    pub availability: ObservationAvailability,
    pub currency: PointCurrencyState,
    pub admitted_epoch: Option<u64>,
    pub lost_epoch: Option<u64>,
    pub known_transport_epoch: Option<u64>,
    pub age_us: Option<DurationMicros>,
    /// Original parser time proof is not reconstructed from normalized clock equality.
    pub time_basis: PointTimeBasis,
    pub limitations: LimitationSet,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PublicTradeInput {
    pub fact: ProviderTradeFact,
    pub quality: PublicTradeQuality,
}
/// Bounded latest committed input per existing namespace, not an execution tape or metric.
#[derive(Clone, Debug, PartialEq)]
pub struct PublicTradeSnapshot {
    pub schema_version: u32,
    pub inputs: Box<[PublicTradeInput]>,
}
#[cfg(test)]
#[path = "public_trade_spec.rs"]
mod spec;
