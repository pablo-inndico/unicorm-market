use v2_market_data_binance::OpenInterestPoller;

use crate::market_worker::MarketWorker;

impl MarketWorker {
    pub(crate) fn ensure_open_interest_adapter(&mut self) {
        if self.interest_poller.is_some() {
            return;
        }
        let Some(config) = self
            .active_authority
            .as_ref()
            .and_then(|authority| authority.open_interest_config.clone())
        else {
            return;
        };
        let Some(provenance) = self.provenance.as_ref() else {
            return;
        };
        match OpenInterestPoller::start_with_provenance_authority(config, provenance.clone()) {
            Ok(poller) => {
                #[cfg(feature = "roadmap-5e")]
                if self
                    .observation
                    .advance_current_open_interest_generation()
                    .is_none()
                {
                    return;
                }
                self.interest_poller = Some(poller);
            }
            Err(_reason) => {
                #[cfg(feature = "roadmap-5e")]
                self.observation
                    .record_current_open_interest_start_failure(_reason);
            }
        }
    }
}

#[cfg(all(test, feature = "roadmap-5e"))]
#[path = "market_worker_open_interest_spec.rs"]
mod spec;
