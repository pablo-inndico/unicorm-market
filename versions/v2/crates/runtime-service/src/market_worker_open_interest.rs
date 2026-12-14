use v2_market_data_binance::OpenInterestPoller;

use crate::market_worker::MarketWorker;
mod poll;
#[cfg(feature = "roadmap-5e")]
pub(crate) mod slot;
#[cfg(feature = "roadmap-5e")]
pub(crate) type ActiveOpenInterestPoller = slot::CurrentOiSource<OpenInterestPoller>;
#[cfg(not(feature = "roadmap-5e"))]
pub(crate) type ActiveOpenInterestPoller = OpenInterestPoller;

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
        #[cfg(feature = "roadmap-5e")]
        let Some(settings) = self.applied_settings_snapshot.clone() else {
            return;
        };
        #[cfg(feature = "roadmap-5e")]
        let started = slot::start_source(
            settings,
            || OpenInterestPoller::start_with_provenance_authority(config, provenance.clone()),
            || self.observation.advance_current_open_interest_generation(),
        );
        #[cfg(not(feature = "roadmap-5e"))]
        let started =
            OpenInterestPoller::start_with_provenance_authority(config, provenance.clone())
                .map(Some);
        match started {
            Ok(Some(poller)) => {
                self.interest_poller = Some(poller);
            }
            Ok(None) => {}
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
