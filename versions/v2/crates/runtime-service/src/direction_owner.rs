//! Direction owner: an additive reader on the post-accept evidence seam.
//! MEASUREMENT ONLY.
//!
//! It runs on the evidence worker, after canonical acceptance and never
//! under the canonical lock. It reads the accepted market snapshot and the
//! evidence snapshot through shared references, so it cannot write to a
//! producer, an ordering or a lock, and it publishes its records through a
//! bounded channel with `try_send`, so it never waits for a reader. A
//! measurement that panics disables the owner instead of the worker. With
//! `direction.mode = off`, the default, no owner exists at all.
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, SyncSender, sync_channel};

use v2_direction_host::{DecisionInput, Measurement, RollingState, measure};
use v2_entry_flow::Instant;
use v2_operation_settings::{DirectionMode, OperationSnapshot};
use v2_runtime_core::{EvidenceSnapshot, MarketEvent, MarketStateSnapshot};

use crate::entry_flow_host::FlowHost;
use crate::flow_status::StatusTally;

/// How one measurement is taken; replaceable so a failure can be tested.
pub(crate) type Measure = fn(
    &MarketStateSnapshot,
    &EvidenceSnapshot,
    &RollingState,
    &OperationSnapshot,
) -> Option<Measurement>;

/// What the owner did, readable from any thread.
#[derive(Default)]
pub(crate) struct DirectionCounters {
    pub(crate) published: AtomicU64,
    /// Records the reader was too slow to take.
    pub(crate) dropped: AtomicU64,
    /// Measurements that panicked; the first one disables the owner.
    pub(crate) failures: AtomicU64,
}

/// The reading end: the published records and the counters. Nothing in
/// the process consumes them yet; the composition root only keeps them alive.
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) struct DirectionReader {
    pub(crate) records: Receiver<Measurement>,
    pub(crate) counters: Arc<DirectionCounters>,
}

pub(crate) struct DirectionOwner {
    settings: Arc<OperationSnapshot>,
    measure: Measure,
    /// Fed by every accepted event, read frozen by every measurement.
    state: RollingState,
    publish: SyncSender<Measurement>,
    counters: Arc<DirectionCounters>,
    last_instant_us: Option<u64>,
    failed: bool,
    /// The simulation chain, when the execution mode asks for it.
    flow: Option<FlowHost>,
    /// What the status file reads of this owner.
    tally: Option<Arc<StatusTally>>,
}

/// Freezes the accepted snapshots and the rolling state and measures them. The receive time of
/// the decision is the latest receive time among what was accepted.
pub(crate) fn measure_snapshots(
    market: &MarketStateSnapshot,
    evidence: &EvidenceSnapshot,
    state: &RollingState,
    settings: &OperationSnapshot,
) -> Option<Measurement> {
    let received = [
        market.last_receive_time_us,
        evidence.executed_flow.receive_time_us,
        evidence.liquidity.receive_time_us,
        evidence.forced_flow.receive_time_us,
        evidence.spot_perpetual.receive_time_us,
    ];
    let received_at_us = received.into_iter().fold(0, u64::max);
    measure(
        &DecisionInput::freeze_rolling(market, evidence, state, received_at_us, settings),
        settings,
    )
}

impl DirectionOwner {
    /// The owner and its reader; `None` unless the mode is `measure`.
    pub(crate) fn start(settings: Arc<OperationSnapshot>) -> Option<(Self, DirectionReader)> {
        Self::with_measure(settings, measure_snapshots)
    }

    pub(crate) fn with_measure(
        settings: Arc<OperationSnapshot>,
        measure: Measure,
    ) -> Option<(Self, DirectionReader)> {
        if settings.direction.host.mode != DirectionMode::Measure {
            return None;
        }
        let (publish, records) = sync_channel(settings.direction.host.log_capacity);
        let counters = Arc::new(DirectionCounters::default());
        let reader = DirectionReader {
            records,
            counters: Arc::clone(&counters),
        };
        let owner = Self {
            state: RollingState::new(&settings),
            settings,
            measure,
            publish,
            counters,
            last_instant_us: None,
            failed: false,
            flow: None,
            tally: None,
        };
        Some((owner, reader))
    }

    /// The owner with the simulation chain reading its measurements.
    pub(crate) fn with_flow(mut self, flow: Option<FlowHost>) -> Self {
        self.flow = flow;
        self
    }

    /// The owner leaving its last event and call for the status file.
    pub(crate) fn with_tally(mut self, tally: Arc<StatusTally>) -> Self {
        self.tally = Some(tally);
        self
    }

    /// One accepted market event with the evidence snapshot it produced.
    pub(crate) fn observe(
        &mut self,
        event: &MarketEvent,
        market: &MarketStateSnapshot,
        evidence: &EvidenceSnapshot,
    ) {
        if self.failed {
            return;
        }
        // The only mutation of the state: one accepted event, applied
        // whole before any measurement reads it.
        let applied = catch_unwind(AssertUnwindSafe(|| {
            self.state.apply(event, market);
        }));
        if applied.is_err() {
            self.failed = true;
            self.counters.failures.fetch_add(1, Ordering::Relaxed);
            return;
        }
        if let Some(tally) = &self.tally {
            tally.event(market.last_exchange_time_us);
        }
        if let Some(flow) = self.flow.as_mut() {
            if let MarketEvent::AggressorTrade(trade) = event {
                flow.traded(event.exchange_time_us(), trade.price);
            }
            flow.observe(market);
        }
        let cadence_us = self.settings.direction.ladder.timing_fast_us;
        let now_us = market.last_exchange_time_us;
        let due = self
            .last_instant_us
            .is_none_or(|last| now_us >= last.saturating_add(cadence_us));
        if !due {
            return;
        }
        self.last_instant_us = Some(now_us);
        let taken = catch_unwind(AssertUnwindSafe(|| {
            (self.measure)(market, evidence, &self.state, &self.settings)
        }));
        let record = match taken {
            Ok(Some(record)) => record,
            Ok(None) => return,
            Err(_) => {
                self.failed = true;
                self.counters.failures.fetch_add(1, Ordering::Relaxed);
                return;
            }
        };
        if let Some(tally) = &self.tally {
            tally.call(record.call().word());
            tally.live(crate::flow_status::LiveView::of(&record));
        }
        if let Some(flow) = self.flow.as_mut() {
            flow.decide(&Instant::of(&record), market);
        }
        let counter = match self.publish.try_send(record) {
            Ok(()) => &self.counters.published,
            Err(_) => &self.counters.dropped,
        };
        counter.fetch_add(1, Ordering::Relaxed);
    }
}

#[cfg(test)]
#[path = "direction_owner_spec.rs"]
pub(crate) mod spec;

#[cfg(test)]
#[path = "direction_worker_spec.rs"]
mod worker_spec;

#[cfg(test)]
#[path = "direction_flow_spec.rs"]
mod flow_spec;
