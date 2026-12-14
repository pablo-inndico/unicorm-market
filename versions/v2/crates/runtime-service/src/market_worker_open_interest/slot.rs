//! Source-instance identity, bound only after successful external poller creation.
use v2_runtime_core::{MarketEvent, SharedSettingsSnapshot, SourceVenue};

/// Keeps the complete creation snapshot as source evidence, not active configuration.
/// Every binding check receives the complete current snapshot independently.
#[derive(Clone, Debug)]
pub(crate) struct CurrentOiSourceBinding {
    generation: u64,
    created_with: SharedSettingsSnapshot,
}
impl CurrentOiSourceBinding {
    pub(crate) fn generation(&self) -> u64 {
        self.generation
    }
    pub(crate) fn created_with(&self) -> &SharedSettingsSnapshot {
        &self.created_with
    }
    pub(crate) fn matches_settings(&self, current: &SharedSettingsSnapshot) -> bool {
        self.generation > 0
            && self.created_with().pair() == current.pair()
            && self.created_with().candidate().open_interest_poll_us
                == current.candidate().open_interest_poll_us
    }
}

/// The binding and transport share one lifetime; this wrapper promises no worker join.
pub(crate) struct CurrentOiSource<T> {
    transport: T,
    binding: CurrentOiSourceBinding,
}

/// Not cloneable: one captured event travels through canonical acceptance once.
pub(crate) struct CapturedCurrentOiEvent {
    event: MarketEvent,
    binding: CurrentOiSourceBinding,
    time: Option<v2_market_data_binance::source_time::SourceTimeEvidence>,
}
impl CapturedCurrentOiEvent {
    pub(crate) fn time_evidence(
        &self,
    ) -> Option<v2_market_data_binance::source_time::SourceTimeEvidence> {
        self.time
    }
    pub(crate) fn into_parts(self) -> (MarketEvent, CurrentOiSourceBinding) {
        (self.event, self.binding)
    }
}

impl<T> CurrentOiSource<T> {
    pub(crate) fn transport(&self) -> &T {
        &self.transport
    }
    pub(crate) fn binding(&self) -> &CurrentOiSourceBinding {
        &self.binding
    }
    pub(crate) fn capture_with_time(
        &self,
        parsed: v2_market_data_binance::source_time::ParsedOpenInterest,
    ) -> Option<CapturedCurrentOiEvent> {
        let (event, time) = parsed.into_parts();
        time.basis_for_open_interest(&event)?;
        let mut captured = self.capture(event)?;
        captured.time = Some(time);
        Some(captured)
    }
    pub(crate) fn capture(&self, event: MarketEvent) -> Option<CapturedCurrentOiEvent> {
        let MarketEvent::OpenInterest(sample) = &event else {
            return None;
        };
        if sample.source.venue != SourceVenue::FuturesPerpetual
            || sample.source.instrument != self.binding.created_with.pair().as_str()
        {
            return None;
        }
        Some(CapturedCurrentOiEvent {
            event,
            binding: self.binding.clone(),
            time: None,
        })
    }
}

/// The generation callback is called after start success, never on failed start.
/// None preserves the prior exhaustion behavior: drop the transport, install nothing.
pub(crate) fn start_source<T>(
    settings: SharedSettingsSnapshot,
    start: impl FnOnce() -> Result<T, String>,
    next_generation: impl FnOnce() -> Option<u64>,
) -> Result<Option<CurrentOiSource<T>>, String> {
    let transport = start()?;
    let Some(generation) = next_generation().filter(|value| *value > 0) else {
        return Ok(None);
    };
    Ok(Some(CurrentOiSource {
        transport,
        binding: CurrentOiSourceBinding {
            generation,
            created_with: settings,
        },
    }))
}

#[cfg(test)]
#[path = "slot_spec.rs"]
mod spec;
