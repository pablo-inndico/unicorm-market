//! Polled open interest taken beside the stream clock.
//!
//! The venue stamps a polled open interest with the time of its own
//! snapshot, which lags the depth and trade streams by seconds. Through the
//! stream path such a sample is always behind the open step of the grid and
//! is refused as late, so the open-interest pieces never see a change. The
//! sample is a level, not a step of the clock: it replaces the live open
//! interest without moving the clock, and only a sample newer than the last
//! taken one counts.
use v2_runtime_core::OpenInterestSample;

use crate::state::{Applied, RollingState};

impl RollingState {
    /// Takes one polled open interest as the live level. A sample not
    /// newer than the last taken one is a duplicate.
    pub fn note_open_interest(&mut self, sample: &OpenInterestSample) -> Applied {
        let at_us = sample.source.event_time_us;
        if self.events.oi_at_us.is_some_and(|last| at_us <= last) {
            return Applied::Duplicate;
        }
        self.grid.set_open_interest(sample.open_interest_base);
        self.events.open_interest(at_us);
        Applied::Taken
    }
}
