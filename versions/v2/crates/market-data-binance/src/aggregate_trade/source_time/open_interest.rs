//! One decode produces the canonical OI event and its original clock evidence.
use super::SourceTimeEvidence;
use crate::parse_support::{decimal, millis, required_text};
use serde_json::Value;
use v2_runtime_core::{MarketEvent, OpenInterestSample, SourceIdentity, SourceVenue};

/// Immutable event-plus-evidence sample from the same response parsing attempt.
#[derive(Clone, Debug, PartialEq)]
pub struct ParsedOpenInterest {
    event: MarketEvent,
    time: SourceTimeEvidence,
}
impl ParsedOpenInterest {
    #[must_use]
    pub fn event(&self) -> &MarketEvent {
        &self.event
    }
    /// Event-only compatibility explicitly discards original clock evidence.
    #[must_use]
    pub fn into_event(self) -> MarketEvent {
        self.event
    }
    /// Consume both members together at the original bounded transport boundary.
    #[must_use]
    pub fn into_parts(self) -> (MarketEvent, SourceTimeEvidence) {
        (self.event, self.time)
    }
}
/// Parse exactly once with unchanged canonical/error semantics and optional time evidence.
#[allow(clippy::too_many_arguments)]
pub fn parse_open_interest_with_time(
    payload: &str,
    received_time_us: u64,
    sample_id: u64,
    requested_cadence_us: u64,
    observed_cadence_us: Option<u64>,
    source_revision: u64,
    source_fingerprint: u64,
    rate_limited: bool,
) -> Result<ParsedOpenInterest, String> {
    let data: Value = serde_json::from_str(payload).map_err(|e| e.to_string())?;
    let native = millis(&data, "time")?;
    let event_time_us = native.unwrap_or(received_time_us);
    let event = MarketEvent::OpenInterest(OpenInterestSample {
        source: SourceIdentity {
            venue: SourceVenue::FuturesPerpetual,
            instrument: required_text(&data, "symbol")?.to_owned(),
            sequence: sample_id,
            event_time_us,
            receive_time_us: received_time_us,
            source_revision,
            source_fingerprint,
        },
        open_interest_base: decimal(&data, "openInterest")?,
        requested_cadence_us,
        observed_cadence_us,
        rate_limited,
    });
    let time = SourceTimeEvidence::oi(&event, native).unwrap_or_default();
    Ok(ParsedOpenInterest { event, time })
}
