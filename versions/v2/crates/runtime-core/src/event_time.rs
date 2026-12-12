//! One clock for every market event: the exchange event time.
use crate::{MarketEvent, UnixMicros, session_runtime_event::market_event_identity};

impl MarketEvent {
    /// When the exchange says the event happened.
    #[must_use]
    pub fn exchange_time_us(&self) -> UnixMicros {
        market_event_identity(self, 0).2
    }

    /// When this process received the event, on the local clock.
    #[must_use]
    pub fn received_time_us(&self) -> UnixMicros {
        market_event_identity(self, 0).1
    }
}

#[cfg(test)]
#[path = "event_time_spec.rs"]
pub(crate) mod spec;
