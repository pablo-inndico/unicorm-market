//! Direct cumulative liquidation snapshot facts, independent of provider I/O.
mod exact_sum;
mod formula;
mod reducer;
mod snapshot;
mod view;
use crate::{
    DataClass, IdentityError, IdentityProvenance, LimitationCode, MarketFamily, ObservationFamily,
    ObservationHeader, SourceRoute,
};
pub use formula::{LiquidationFormulaError, observed_snapshot_notional};
pub use reducer::LiquidationReducer;
pub use snapshot::{LiquidationObservationSnapshot, LiquidationSnapshotFact};
use v2_runtime_core::{PriceQuotePerBase, UnixMicros};
pub use view::{
    LIQUIDATION_FORMULA_VERSION, LiquidationApplyOutcome, LiquidationRateBasis,
    LiquidationSideView, LiquidationWindowView, MAX_LIQUIDATION_SAMPLES, qualify_liquidation_view,
};

/// Provider amount; interpret only with the closed quantity-unit discriminator.
pub type ProviderLiquidationQuantity = f64;

macro_rules! codes {
    ($name:ident { $($variant:ident = $code:literal),+ $(,)? }) => {
        #[derive(Clone, Copy, Debug, Eq, PartialEq)]
        pub enum $name { $($variant),+ }
        impl $name {
            pub const fn code(self) -> u8 { match self { $(Self::$variant => $code),+ } }
            pub const fn from_code(code: u8) -> Result<Self, IdentityError> {
                match code { $($code => Ok(Self::$variant),)+ _ => Err(IdentityError::UnknownCode) }
            }
        }
    };
}
codes! { LiquidationOrderSide { Buy = 1, Sell = 2 } }
codes! { LiquidationQuantityUnit { BaseAsset = 1, Contracts = 2 } }
codes! { LiquidationOrderStatus {
    New = 1, PartiallyFilled = 2, Filled = 3, Canceled = 4,
    Rejected = 5, Expired = 6, ExpiredInMatch = 7,
} }

/// A bounded source instrument, distinct from the header's pair identity.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct LiquidationInstrument {
    bytes: [u8; 32],
    len: u8,
}
impl LiquidationInstrument {
    pub fn new(value: &str) -> Result<Self, IdentityError> {
        if !(5..=32).contains(&value.len())
            || !value
                .bytes()
                .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_')
        {
            return Err(IdentityError::InvalidPair);
        }
        let mut bytes = [0; 32];
        bytes[..value.len()].copy_from_slice(value.as_bytes());
        Ok(Self {
            bytes,
            len: value.len() as u8,
        })
    }
    pub fn as_str(&self) -> &str {
        std::str::from_utf8(&self.bytes[..usize::from(self.len)])
            .expect("validated instrument ASCII")
    }
}

/// Raw provider snapshot; filled_quantity is cumulative, not an incremental fill.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LiquidationDetails {
    pub instrument: LiquidationInstrument,
    pub side: LiquidationOrderSide,
    pub status: LiquidationOrderStatus,
    pub quantity_unit: LiquidationQuantityUnit,
    pub order_price: PriceQuotePerBase,
    /// Provider zero is retained only when cumulative filled quantity is zero.
    pub average_price: PriceQuotePerBase,
    pub original_quantity: ProviderLiquidationQuantity,
    pub last_filled_quantity: ProviderLiquidationQuantity,
    pub filled_quantity: ProviderLiquidationQuantity,
    pub trade_time_us: UnixMicros,
}
impl LiquidationDetails {
    /// Validate numerical shape; header binding is a separate mandatory check.
    pub fn is_valid(&self) -> bool {
        self.trade_time_us > 0
            && self.order_price.is_finite()
            && self.order_price > 0.0
            && self.average_price.is_finite()
            && self.average_price >= 0.0
            && [
                self.original_quantity,
                self.last_filled_quantity,
                self.filled_quantity,
            ]
            .into_iter()
            .all(|q| q.is_finite() && q >= 0.0)
            && self.original_quantity > 0.0
            && self.last_filled_quantity <= self.filled_quantity
            && self.filled_quantity <= self.original_quantity
            && (self.filled_quantity == 0.0 || self.average_price > 0.0)
    }
    /// The normalized provider sequence is zero: unreported, never derived from time.
    pub fn matches_header(&self, h: &ObservationHeader) -> bool {
        let s = h.sample.source;
        self.is_valid()
            && h.schema_version == crate::OBSERVATION_SCHEMA_VERSION
            && h.data_class == DataClass::DirectMarketEvent
            && h.family == ObservationFamily::ForcedLiquidation
            && s.route == SourceRoute::ForcedLiquidation
            && s.source_generation > 0
            && h.sample.provider_sequence == 0
            && self.trade_time_us <= h.sample.event_time_us
            && h.sample.event_time_us <= h.sample.receive_time_us
            && h.limitations
                .contains(LimitationCode::PartialProviderCoverage)
            && match s.provenance {
                IdentityProvenance::RouteConfigured => h
                    .limitations
                    .contains(LimitationCode::PayloadIdentityMissing),
                IdentityProvenance::PayloadVerified => !h
                    .limitations
                    .contains(LimitationCode::PayloadIdentityMissing),
                IdentityProvenance::CompatibilityRoute => false,
            }
            && match (s.market_family, self.quantity_unit) {
                (MarketFamily::UsdM, LiquidationQuantityUnit::BaseAsset) => {
                    self.instrument.as_str() == s.pair.as_str()
                }
                (MarketFamily::CoinM, LiquidationQuantityUnit::Contracts) => true,
                _ => false,
            }
    }
}
