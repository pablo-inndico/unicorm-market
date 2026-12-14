//! Additional immutable facts from the existing partial liquidation stream.
//! Quantities are cumulative provider snapshots, never incremental unique fills.
use crate::{AdapterPairIdentity, FuturesMarketFamily};
use v2_runtime_core::{PriceQuotePerBase, UnixMicros};

mod parsing;
pub(crate) use parsing::project;
#[cfg(test)]
mod spec;

/// Provider amount interpreted only with its mandatory quantity-unit discriminator.
pub type ProviderLiquidationQuantity = f64;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LiquidationQuantityUnit {
    BaseAsset,
    Contracts,
}

/// Provider order side; this does not label a liquidated position as long/short.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LiquidationSide {
    Buy,
    Sell,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LiquidationStatus {
    New,
    PartiallyFilled,
    Filled,
    Canceled,
    Rejected,
    Expired,
    ExpiredInMatch,
}

/// Bounded instrument identity, including COIN-M underscores; distinct from pair.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct LiquidationSymbol {
    bytes: [u8; 32],
    len: u8,
}
impl LiquidationSymbol {
    pub fn new(value: &str) -> Option<Self> {
        if !(5..=32).contains(&value.len())
            || !value
                .bytes()
                .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_')
        {
            return None;
        }
        let mut bytes = [0; 32];
        bytes[..value.len()].copy_from_slice(value.as_bytes());
        Some(Self {
            bytes,
            len: value.len() as u8,
        })
    }
    #[must_use]
    pub fn as_str(&self) -> &str {
        std::str::from_utf8(&self.bytes[..usize::from(self.len)])
            .expect("validated ASCII liquidation instrument")
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LiquidationRejection {
    IdentityMismatch,
    InvalidTime,
    InvalidSide,
    InvalidStatus,
    InvalidPrice,
    InvalidQuantity,
}

/// Validated adapter-local provider facts; no domain metric or storage authority.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LiquidationCompanion {
    /// Original configured socket route, not inferred from the counter.
    pub route: crate::FuturesStreamRoute,
    pub symbol: LiquidationSymbol,
    pub pair: AdapterPairIdentity,
    pub market_family: FuturesMarketFamily,
    pub quantity_unit: LiquidationQuantityUnit,
    pub payload_identity_missing: bool,
    pub side: LiquidationSide,
    pub status: LiquidationStatus,
    pub order_price: PriceQuotePerBase,
    pub average_price: PriceQuotePerBase,
    pub original_quantity: ProviderLiquidationQuantity,
    pub last_filled_quantity: ProviderLiquidationQuantity,
    pub filled_quantity: ProviderLiquidationQuantity,
    pub event_time_us: UnixMicros,
    pub trade_time_us: UnixMicros,
    pub receive_time_us: UnixMicros,
    pub source_generation: u64,
    pub source_revision: u64,
    pub source_fingerprint: u64,
}
impl LiquidationCompanion {
    /// Permanent provider limitation, independent of freshness or sample count.
    pub const fn partial_coverage(&self) -> bool {
        true
    }
    /// Latest-per-symbol snapshot interval; not a complete-event cadence.
    pub const fn provider_window_us(&self) -> u64 {
        1_000_000
    }
}

/// Typed refusal retains configured origin and actual observation clocks.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct LiquidationRejectionBoundary {
    /// Original configured socket route, not inferred from the counter.
    pub route: crate::FuturesStreamRoute,
    pub reason: LiquidationRejection,
    pub symbol: Option<LiquidationSymbol>,
    pub pair: Option<AdapterPairIdentity>,
    pub market_family: FuturesMarketFamily,
    pub source_generation: u64,
    pub source_revision: u64,
    pub source_fingerprint: u64,
    pub event_time_us: UnixMicros,
    pub receive_time_us: UnixMicros,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum LiquidationCompanionDisposition {
    Available(LiquidationCompanion),
    Rejected(LiquidationRejectionBoundary),
}
