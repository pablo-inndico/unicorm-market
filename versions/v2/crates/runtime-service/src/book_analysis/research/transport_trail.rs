//! Bounded trail of source-transport transitions for study receipts.
//!
//! Earlier terminal studies could not say which route failed, when, or why:
//! the service log holds only its startup line and adapter status is live
//! state that is gone after the stop. The research worker already reads the
//! runtime state each turn, so it records each change of a route's connection
//! state, generation, recovery cause and detail, or loss count here and copies the trail
//! into `status.json` and `failure.json`. Fixed capacity, no I/O of its own,
//! no producer change.
use serde_json::{Value, json};
use std::collections::VecDeque;
use v2_market_data_binance::AdapterStatus;

/// Most recent transitions kept; older ones are counted, not stored.
pub(super) const TRAIL_CAPACITY: usize = 32;
const ROUTES: [&str; 3] = ["depth", "market", "spot"];

#[derive(Clone, Debug, Eq, PartialEq)]
struct Mark {
    state: String,
    reason: Option<String>,
    generation: u64,
    cause: Option<String>,
    detail: Option<String>,
    reconnects: u64,
    loss_boundaries: u64,
}

impl Mark {
    fn of(status: &AdapterStatus) -> Self {
        Self {
            state: format!("{:?}", status.state),
            reason: status.reason.clone(),
            generation: status.source_generation,
            cause: status.recovery_cause.clone(),
            detail: status.recovery_detail.clone(),
            reconnects: status.reconnects,
            loss_boundaries: status.loss_boundaries,
        }
    }
}

#[derive(Default)]
pub(super) struct TransportTrail {
    last: [Option<Mark>; 3],
    entries: VecDeque<Value>,
    dropped: u64,
}

impl TransportTrail {
    /// Records the canonical depth, futures market and spot routes if they changed.
    pub(super) fn observe(
        &mut self,
        depth: Option<&AdapterStatus>,
        market: Option<&AdapterStatus>,
        spot: Option<&AdapterStatus>,
        at_us: u64,
    ) {
        for (slot, status) in [depth, market, spot].into_iter().enumerate() {
            let mark = status.map(Mark::of);
            if mark == self.last[slot] {
                continue;
            }
            let entry = match &mark {
                Some(m) => json!({"at_us":at_us,"route":ROUTES[slot],"state":m.state,
                    "reason":m.reason,"source_generation":m.generation,"recovery_cause":m.cause,
                    "recovery_detail":m.detail,"reconnects":m.reconnects,"loss_boundaries":m.loss_boundaries}),
                None => json!({"at_us":at_us,"route":ROUTES[slot],"state":"Absent"}),
            };
            if self.entries.len() == TRAIL_CAPACITY {
                self.entries.pop_front();
                self.dropped += 1;
            }
            self.entries.push_back(entry);
            self.last[slot] = mark;
        }
    }

    pub(super) fn to_json(&self) -> Value {
        json!({"capacity":TRAIL_CAPACITY,"dropped":self.dropped,"transitions":self.entries})
    }
}

#[cfg(test)]
#[path = "transport_trail_spec.rs"]
mod spec;
