use std::time::Instant;

use v2_market_data_binance::{
    FuturesMarketFamily as AdapterMarketFamily,
    rpi_depth::{
        RpiDepthDelta as AdapterDelta, RpiDepthMetadataEndpoint as AdapterMetadataEndpoint,
        RpiDepthMetadataFilter as AdapterMetadataFilter, RpiDepthPayload as AdapterPayload,
        RpiDepthSnapshot as AdapterSnapshot,
    },
};
use v2_market_observation::{
    IdentityProvenance, MarketFamily, PairIdentity, RpiDepthDelta, RpiDepthGridEndpoint,
    RpiDepthGridFilter, RpiDepthGridProvenance, RpiDepthObservation, RpiDepthSnapshot,
    SourceIdentity, SourceRoute, VenueId,
};
use v2_runtime_core::SharedSettingsSnapshot;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum RpiDepthMapError {
    UnsupportedMarketFamily,
    InvalidPair,
    SettingsIdentityMismatch,
}

#[derive(Clone, Debug)]
pub(crate) struct RpiDepthWorkItem {
    pub(crate) observation: RpiDepthObservation,
    pub(crate) settings: SharedSettingsSnapshot,
    pub(crate) charged_bytes: usize,
    #[allow(dead_code)]
    pub(crate) admitted_at: Instant,
}

pub(crate) fn map_rpi_depth(
    payload: AdapterPayload,
    settings: SharedSettingsSnapshot,
) -> Result<RpiDepthWorkItem, RpiDepthMapError> {
    let observation = match payload {
        AdapterPayload::Snapshot(value) => {
            RpiDepthObservation::Snapshot(map_snapshot(value, &settings)?)
        }
        AdapterPayload::Delta(value) => RpiDepthObservation::Delta(map_delta(value, &settings)?),
    };
    let charged_bytes = observation.charged_bytes();
    Ok(RpiDepthWorkItem {
        observation,
        settings,
        charged_bytes,
        admitted_at: Instant::now(),
    })
}

pub(crate) fn payload_generation(payload: &AdapterPayload) -> u64 {
    match payload {
        AdapterPayload::Snapshot(value) => value.source_generation,
        AdapterPayload::Delta(value) => value.source_generation,
    }
}

fn map_snapshot(
    value: AdapterSnapshot,
    settings: &SharedSettingsSnapshot,
) -> Result<RpiDepthSnapshot, RpiDepthMapError> {
    let identity = source_identity(
        &value.identity,
        value.source_generation,
        IdentityProvenance::RouteConfigured,
        settings,
    )?;
    Ok(RpiDepthSnapshot {
        identity,
        last_update_id: value.last_update_id,
        event_time_us: value.event_time_us,
        transaction_time_us: value.transaction_time_us,
        transport_receive_time_us: value.transport_receive_time_us,
        admission_time_us: value.admission_time_us,
        apply_ordinal: value.apply_ordinal,
        grid: value.grid,
        grid_provenance: Some(grid_provenance(
            &value.identity,
            value.source_generation,
            value.metadata_fetch_time_us,
            value.metadata_endpoint,
            value.price_filter,
            value.quantity_filter,
        )?),
        bids: value.bids,
        asks: value.asks,
        provider_hides_crossed_levels: value.provider_hides_crossed_levels,
    })
}

fn map_delta(
    value: AdapterDelta,
    settings: &SharedSettingsSnapshot,
) -> Result<RpiDepthDelta, RpiDepthMapError> {
    let identity = source_identity(
        &value.identity,
        value.source_generation,
        IdentityProvenance::PayloadVerified,
        settings,
    )?;
    Ok(RpiDepthDelta {
        identity,
        event_time_us: value.event_time_us,
        transaction_time_us: value.transaction_time_us,
        first_update_id: value.first_update_id,
        final_update_id: value.final_update_id,
        previous_final_update_id: value.previous_final_update_id,
        transport_receive_time_us: value.transport_receive_time_us,
        admission_time_us: value.admission_time_us,
        apply_ordinal: value.apply_ordinal,
        grid: value.grid,
        grid_provenance: Some(grid_provenance(
            &value.identity,
            value.source_generation,
            value.metadata_fetch_time_us,
            value.metadata_endpoint,
            value.price_filter,
            value.quantity_filter,
        )?),
        bids: value.bids,
        asks: value.asks,
    })
}

#[allow(clippy::too_many_arguments)]
fn grid_provenance(
    identity: &v2_market_data_binance::rpi_depth::RpiDepthIdentity,
    source_generation: u64,
    metadata_fetch_time_us: u64,
    endpoint: AdapterMetadataEndpoint,
    price_filter: AdapterMetadataFilter,
    quantity_filter: AdapterMetadataFilter,
) -> Result<RpiDepthGridProvenance, RpiDepthMapError> {
    let market_family = match identity.market_family {
        AdapterMarketFamily::UsdM => MarketFamily::UsdM,
        AdapterMarketFamily::CoinM => return Err(RpiDepthMapError::UnsupportedMarketFamily),
    };
    let symbol = PairIdentity::new(&identity.symbol).map_err(|_| RpiDepthMapError::InvalidPair)?;
    let endpoint = match endpoint {
        AdapterMetadataEndpoint::UsdMExchangeInfo => RpiDepthGridEndpoint::BinanceUsdMExchangeInfo,
    };
    let map_filter = |value| match value {
        AdapterMetadataFilter::PriceFilterTickSize => RpiDepthGridFilter::PriceFilterTickSize,
        AdapterMetadataFilter::LotSizeStepSize => RpiDepthGridFilter::LotSizeStepSize,
    };
    Ok(RpiDepthGridProvenance {
        endpoint,
        market_family,
        symbol,
        price_filter: map_filter(price_filter),
        quantity_filter: map_filter(quantity_filter),
        metadata_fetch_time_us,
        source_generation,
    })
}

fn source_identity(
    identity: &v2_market_data_binance::rpi_depth::RpiDepthIdentity,
    source_generation: u64,
    provenance: IdentityProvenance,
    settings: &SharedSettingsSnapshot,
) -> Result<SourceIdentity, RpiDepthMapError> {
    if identity.source_revision != settings.revision()
        || identity.source_fingerprint != settings.fingerprint()
        || identity.pair != settings.pair().as_str()
        || identity.symbol != identity.pair
    {
        return Err(RpiDepthMapError::SettingsIdentityMismatch);
    }
    let market_family = match identity.market_family {
        AdapterMarketFamily::UsdM => MarketFamily::UsdM,
        AdapterMarketFamily::CoinM => return Err(RpiDepthMapError::UnsupportedMarketFamily),
    };
    let pair = PairIdentity::new(&identity.pair).map_err(|_| RpiDepthMapError::InvalidPair)?;
    Ok(SourceIdentity::new(
        VenueId::Binance,
        market_family,
        pair,
        SourceRoute::RpiDepth,
        provenance,
        source_generation,
        identity.source_revision,
        identity.source_fingerprint,
    ))
}
