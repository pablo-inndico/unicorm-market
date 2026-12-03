//! Scalar observation of existing state; no deep arrays, locks or calculations.
use crate::{BookValidity, MarketStateSnapshot};
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct MarketSourceState {
    pub validity: BookValidity,
    pub source_generation: u64,
    pub sequence: u64,
    pub received_at_us: u64,
    pub update_count: u64,
    pub checksum: u64,
}
impl MarketStateSnapshot {
    pub fn source_state(&self) -> MarketSourceState {
        MarketSourceState {
            validity: self.validity,
            source_generation: self.source_generation,
            sequence: self.last_update_id,
            received_at_us: self.last_receive_time_us,
            update_count: self.update_count,
            checksum: self.checksum,
        }
    }
}
