use crate::FailureCode;

/// Normalized input accepted by the canonical runtime path.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct NormalizedEvent {
    pub event_id: u64,
    pub revision: u64,
    pub source_event_us: Option<u64>,
    pub received_us: u64,
    pub canonical_us: u64,
    pub source: String,
    pub freshness_us: Option<u64>,
    pub failure: FailureCode,
}

impl NormalizedEvent {
    #[must_use]
    pub fn new(
        event_id: u64,
        revision: u64,
        received_us: u64,
        canonical_us: u64,
        source: impl Into<String>,
    ) -> Self {
        Self {
            event_id,
            revision,
            source_event_us: None,
            received_us,
            canonical_us,
            source: source.into(),
            freshness_us: canonical_us.checked_sub(received_us),
            failure: FailureCode::None,
        }
    }

    /// Builds an event with separate exchange, local-receive, and canonical clocks.
    #[must_use]
    pub fn with_source_time(
        event_id: u64,
        revision: u64,
        source_event_us: u64,
        received_us: u64,
        canonical_us: u64,
        source: impl Into<String>,
    ) -> Self {
        let mut event = Self::new(event_id, revision, received_us, canonical_us, source);
        event.source_event_us = Some(source_event_us);
        event
    }

    pub fn validate(&self) -> Result<(), FailureCode> {
        if self.revision == 0 || self.event_id == 0 || self.source.trim().is_empty() {
            return Err(FailureCode::InvalidConfiguration);
        }
        if self.canonical_us < self.received_us {
            return Err(FailureCode::InvalidConfiguration);
        }
        if self.failure != FailureCode::None {
            return Err(self.failure);
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "event_spec.rs"]
mod spec;
