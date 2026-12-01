//! Same bounded queue, one dequeue owner, original provenance read exactly once.
use super::*;
use crate::source_time::{ParsedOpenInterest, parse_open_interest_with_time};
use std::sync::mpsc::TryRecvError;
impl OpenInterestPoller {
    /// Non-blocking poll preserving original time evidence; owns depth accounting.
    pub fn poll_with_time(&self) -> Result<Option<ParsedOpenInterest>, String> {
        match self.receiver.try_recv() {
            Ok(sample) => {
                self.depth.fetch_sub(1, Ordering::Relaxed);
                Ok(Some(sample))
            }
            Err(TryRecvError::Empty) => Ok(None),
            Err(TryRecvError::Disconnected) => Err("open-interest worker disconnected".to_owned()),
        }
    }
}
#[allow(clippy::too_many_arguments)]
pub(super) fn parse_sample_with_time(
    payload: &str,
    received_time_us: u64,
    sample_id: u64,
    requested_cadence_us: u64,
    observed_cadence_us: Option<u64>,
    rate_limited: bool,
    provenance: &SourceProvenanceAuthority,
) -> Result<ParsedOpenInterest, String> {
    let current = provenance.load();
    parse_open_interest_with_time(
        payload,
        received_time_us,
        sample_id,
        requested_cadence_us,
        observed_cadence_us,
        current.source_revision,
        current.source_fingerprint,
        rate_limited,
    )
}
#[cfg(test)]
#[path = "timed_spec.rs"]
mod spec;
