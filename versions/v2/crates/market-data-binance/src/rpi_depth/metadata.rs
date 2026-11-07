use v2_runtime_core::InstrumentGrid;

use super::contract::{RpiDepthError, RpiDepthErrorCode, RpiDepthIdentity, RpiDepthParseContext};
use crate::FuturesMarketFamily;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RpiDepthMetadata {
    pub symbol: String,
    pub pair: String,
    pub market_family: FuturesMarketFamily,
    pub grid: InstrumentGrid,
    pub metadata_fetch_time_us: u64,
    pub source_generation: u64,
    pub endpoint: RpiDepthMetadataEndpoint,
    pub price_filter: RpiDepthMetadataFilter,
    pub quantity_filter: RpiDepthMetadataFilter,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RpiDepthMetadataEndpoint {
    UsdMExchangeInfo,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RpiDepthMetadataFilter {
    PriceFilterTickSize,
    LotSizeStepSize,
}

pub(super) fn require_usd_m(identity: &RpiDepthIdentity) -> Result<(), RpiDepthError> {
    (identity.market_family == FuturesMarketFamily::UsdM)
        .then_some(())
        .ok_or_else(|| {
            RpiDepthError::new(
                RpiDepthErrorCode::UnsupportedRoute,
                "RPI depth is unsupported for this futures family",
            )
        })
}

pub(super) fn require_metadata_context(
    metadata: &RpiDepthMetadata,
    context: &RpiDepthParseContext,
) -> Result<(), RpiDepthError> {
    let identity = &context.identity;
    (metadata.source_generation == context.source_generation
        && metadata.metadata_fetch_time_us > 0
        && metadata.market_family == identity.market_family
        && metadata.symbol.eq_ignore_ascii_case(&identity.symbol)
        && metadata.pair.eq_ignore_ascii_case(&identity.pair))
    .then_some(())
    .ok_or_else(|| {
        RpiDepthError::new(
            RpiDepthErrorCode::IdentityMismatch,
            "RPI metadata provenance does not match parse context",
        )
    })
}
