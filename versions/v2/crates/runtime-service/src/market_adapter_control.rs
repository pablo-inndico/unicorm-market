use std::sync::{Arc, Mutex};

use v2_market_data_binance::{
    BinancePublicAdapter, SourceGenerationClock, SourceProvenanceAuthority,
};
use v2_runtime_core::{InstrumentGrid, MarketEvent, MarketStateSnapshot};

use crate::{MarketAdapterAuthority, RuntimeState};

#[derive(Default)]
pub(crate) struct DepthGenerationTracker {
    clock: SourceGenerationClock,
}

impl DepthGenerationTracker {
    pub(crate) fn observe(&mut self, generation: u64) {
        self.clock.observe(generation);
    }

    pub(crate) fn high_water(&self) -> u64 {
        self.clock.high_water()
    }

    pub(crate) fn clock(&self) -> SourceGenerationClock {
        self.clock.clone()
    }

    #[cfg(test)]
    pub(crate) fn floor(&self, canonical_generation: u64, adapter_generation: u64) -> u64 {
        depth_generation_floor(self.high_water(), canonical_generation, adapter_generation)
    }
}

pub(crate) fn start_futures_adapter(
    mut config: v2_market_data_binance::AdapterConfig,
    state: &Arc<Mutex<RuntimeState>>,
    owns_depth: bool,
    generation_high_water: u64,
    generation_clock: Option<SourceGenerationClock>,
    provenance: SourceProvenanceAuthority,
) -> Option<BinancePublicAdapter> {
    if owns_depth {
        config.generation_floor = generation_high_water;
        if let Ok(runtime) = state.lock() {
            let canonical = runtime.runtime.market_snapshot();
            config.generation_floor = depth_generation_floor(
                generation_high_water,
                canonical.source_generation,
                runtime
                    .market_status
                    .as_ref()
                    .map_or(0, |status| status.source_generation),
            );
            config.known_grid = known_depth_grid(&canonical, &config.symbol);
        }
    }
    // A clock of the caller learns the floor; a fresh one starts clean.
    let clock = generation_clock
        .inspect(|clock| clock.observe(config.generation_floor))
        .unwrap_or_default();
    let adapter =
        BinancePublicAdapter::start_with_generation_clock_and_provenance(config, clock, provenance)
            .ok()?;
    #[cfg(feature = "direction-measure")]
    crate::flow_status::intake().register(futures_route(owns_depth), adapter.monitor());
    Some(adapter)
}

/// The name of a futures route in the status file.
#[cfg_attr(not(feature = "direction-measure"), allow(dead_code))]
pub(crate) const fn futures_route(owns_depth: bool) -> &'static str {
    if owns_depth {
        "futures_depth"
    } else {
        "futures_market"
    }
}

/// Starts the spot adapter; the status file reads it as route `spot`.
pub(crate) fn start_spot_adapter(
    config: v2_market_data_binance::SpotAdapterConfig,
    provenance: SourceProvenanceAuthority,
) -> Option<v2_market_data_binance::BinanceSpotAdapter> {
    let adapter = v2_market_data_binance::BinanceSpotAdapter::start_with_provenance_authority(
        config, provenance,
    )
    .ok()?;
    #[cfg(feature = "direction-measure")]
    crate::flow_status::intake().register("spot", adapter.monitor());
    Some(adapter)
}

pub(crate) fn refresh_adapter_provenance(
    authority: &SourceProvenanceAuthority,
    source_revision: u64,
    source_fingerprint: u64,
) {
    authority.update(source_revision, source_fingerprint);
}

/// The instrument grid the canonical book already applied for `symbol`, so a
/// new depth generation does not fetch exchangeInfo again. The adapter drops it
/// if the next snapshot does not fit.
pub(crate) fn known_depth_grid(
    canonical: &MarketStateSnapshot,
    symbol: &str,
) -> Option<InstrumentGrid> {
    (canonical.source_generation > 0 && canonical.symbol == symbol).then_some(canonical.grid)
}

pub(crate) fn depth_generation_floor(
    retained_high_water: u64,
    canonical_generation: u64,
    adapter_generation: u64,
) -> u64 {
    retained_high_water
        .max(canonical_generation)
        .max(adapter_generation)
}

pub(crate) fn adapter_requires_restart(
    active: Option<&MarketAdapterAuthority>,
    desired: &MarketAdapterAuthority,
) -> bool {
    active.is_some_and(|authority| {
        !same_optional_futures_transport(
            authority.futures_public_config.as_ref(),
            desired.futures_public_config.as_ref(),
        ) || !same_optional_futures_transport(
            authority.futures_market_config.as_ref(),
            desired.futures_market_config.as_ref(),
        ) || authority.spot_config.as_ref().map(without_spot_provenance)
            != desired.spot_config.as_ref().map(without_spot_provenance)
            || authority
                .open_interest_config
                .as_ref()
                .map(without_interest_provenance)
                != desired
                    .open_interest_config
                    .as_ref()
                    .map(without_interest_provenance)
    })
}

fn same_optional_futures_transport(
    active: Option<&v2_market_data_binance::AdapterConfig>,
    desired: Option<&v2_market_data_binance::AdapterConfig>,
) -> bool {
    match (active, desired) {
        (Some(active), Some(desired)) => same_futures_transport(active, desired),
        (None, None) => true,
        _ => false,
    }
}

fn same_futures_transport(
    active: &v2_market_data_binance::AdapterConfig,
    desired: &v2_market_data_binance::AdapterConfig,
) -> bool {
    let mut active = active.clone();
    let mut desired = desired.clone();
    clear_futures_provenance(&mut active);
    clear_futures_provenance(&mut desired);
    active == desired
}

fn clear_futures_provenance(value: &mut v2_market_data_binance::AdapterConfig) {
    value.source_revision = 0;
    value.source_fingerprint = 0;
    value.generation_floor = 0;
    value.known_grid = None;
}

fn without_spot_provenance(
    value: &v2_market_data_binance::SpotAdapterConfig,
) -> v2_market_data_binance::SpotAdapterConfig {
    let mut value = value.clone();
    value.source_revision = 0;
    value.source_fingerprint = 0;
    value
}

fn without_interest_provenance(
    value: &v2_market_data_binance::OpenInterestConfig,
) -> v2_market_data_binance::OpenInterestConfig {
    let mut value = value.clone();
    value.source_revision = 0;
    value.source_fingerprint = 0;
    value
}

pub(crate) fn stamp_provenance(event: &mut MarketEvent, revision: u64, fingerprint: u64) {
    let source = match event {
        MarketEvent::AggressorTrade(value) => Some(&mut value.source),
        MarketEvent::ReferencePrice(value) => Some(&mut value.source),
        MarketEvent::OpenInterest(value) => Some(&mut value.source),
        MarketEvent::Liquidation(value) => Some(&mut value.source),
        MarketEvent::SpotTrade(value) => Some(&mut value.source),
        MarketEvent::SpotBook(value) => Some(&mut value.source),
        MarketEvent::Trade(_)
        | MarketEvent::DepthSnapshot(_)
        | MarketEvent::Depth(_)
        | MarketEvent::MarkPrice(_) => None,
    };
    if let Some(source) = source {
        source.source_revision = revision;
        source.source_fingerprint = fingerprint;
    }
}

#[cfg(test)]
#[path = "market_adapter_control_spec.rs"]
mod spec;
