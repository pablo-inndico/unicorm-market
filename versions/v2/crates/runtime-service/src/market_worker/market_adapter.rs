//! The existing market-route factory seam, independent of depth/OI ownership.
use super::*;
use v2_market_data_binance::{AdapterConfig, SourceGenerationClock};

impl MarketWorker {
    pub(super) fn ensure_market_adapter_with<F>(
        &mut self,
        state: &Arc<Mutex<RuntimeState>>,
        start: F,
    ) where
        F: FnOnce(
            AdapterConfig,
            &Arc<Mutex<RuntimeState>>,
            bool,
            u64,
            Option<SourceGenerationClock>,
            SourceProvenanceAuthority,
        ) -> Option<BinancePublicAdapter>,
    {
        let Some(authority) = self.active_authority.as_ref() else {
            return;
        };
        let Some(provenance) = self.provenance.as_ref() else {
            return;
        };
        if self.market_adapter.is_none()
            && let Some(config) = authority.futures_market_config.clone()
        {
            self.market_adapter = start(
                config,
                state,
                false,
                0,
                Some(self.market_generations.clone()),
                provenance.clone(),
            );
        }
    }
}

#[cfg(all(test, feature = "roadmap-5e"))]
#[path = "market_adapter_spec.rs"]
mod spec;

#[cfg(all(test, feature = "roadmap-5e"))]
#[path = "worker_exit_spec.rs"]
mod worker_exit_spec;
