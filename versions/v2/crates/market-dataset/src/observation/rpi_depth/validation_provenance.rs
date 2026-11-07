use v2_market_observation::{
    MarketFamily, RpiDepthGridEndpoint, RpiDepthGridFilter, RpiDepthGridProvenance, SourceIdentity,
    SourceRoute, VenueId,
};
use v2_runtime_core::InstrumentGrid;

use super::{RpiDepthGenerationMetadata, RpiDepthGenerationRecord};

pub(super) fn validate_identity(value: SourceIdentity) -> Result<(), String> {
    if value.venue != VenueId::Binance
        || value.market_family != MarketFamily::UsdM
        || value.route != SourceRoute::RpiDepth
        || value.source_generation == 0
    {
        return Err("invalid RPI source identity".to_owned());
    }
    Ok(())
}

pub(super) fn validate_generation_provenance(
    value: &RpiDepthGenerationRecord,
) -> Result<(), String> {
    if let RpiDepthGenerationMetadata::Exact { grid, provenance } = value.metadata {
        validate_grid_provenance(value.identity, grid, provenance)?;
        if provenance.metadata_fetch_time_us > value.transition_time_us {
            return Err("RPI grid provenance follows generation transition".to_owned());
        }
    }
    Ok(())
}

pub(super) fn validate_observation_provenance(
    identity: SourceIdentity,
    grid: InstrumentGrid,
    provenance: Option<RpiDepthGridProvenance>,
    transport_receive_time_us: u64,
) -> Result<(), String> {
    if let Some(provenance) = provenance {
        validate_grid_provenance(identity, grid, provenance)?;
        if provenance.metadata_fetch_time_us > transport_receive_time_us {
            return Err("RPI grid provenance follows observation transport".to_owned());
        }
    }
    Ok(())
}

fn validate_grid_provenance(
    identity: SourceIdentity,
    grid: InstrumentGrid,
    provenance: RpiDepthGridProvenance,
) -> Result<(), String> {
    if grid.validate().is_err()
        || provenance.endpoint != RpiDepthGridEndpoint::BinanceUsdMExchangeInfo
        || provenance.market_family != identity.market_family
        || provenance.market_family != MarketFamily::UsdM
        || provenance.symbol != identity.pair
        || provenance.price_filter != RpiDepthGridFilter::PriceFilterTickSize
        || provenance.quantity_filter != RpiDepthGridFilter::LotSizeStepSize
        || provenance.metadata_fetch_time_us == 0
        || provenance.source_generation != identity.source_generation
    {
        return Err("invalid RPI grid provenance".to_owned());
    }
    Ok(())
}
