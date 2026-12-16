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
    u64,
    u64,
) -> Option<Measurement>;

/// What the owner did, readable from any thread.
#[derive(Default)]
pub(crate) struct DirectionCounters {
    pub(crate) published: AtomicU64,
    /// Records the reader was too slow to take.
    pub(crate) dropped: AtomicU64,
    pub(crate) late: AtomicU64,
    pub(crate) foreign: AtomicU64,
    pub(crate) duplicate: AtomicU64,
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

#[path = "direction_observation.rs"]
mod observation;
#[path = "direction_order.rs"]
mod order;
#[path = "direction_scope.rs"]
mod scope;
#[path = "direction_warm.rs"]
pub(crate) mod warm;
use order::Ordered;

pub(crate) struct DirectionOwner {
    ordered: Ordered,
    settings: Arc<OperationSnapshot>,
    scope_unpublished: bool,
    applied: Option<(v2_runtime_core::SharedSettingsSnapshot, Arc<str>)>,
    measure: Measure,
    now_us: fn() -> u64,
    /// Fed by every accepted event, read frozen by every measurement.
    state: RollingState,
    publish: SyncSender<Measurement>,
    counters: Arc<DirectionCounters>,
    last_instant_us: Option<u64>,
    clock: Option<(u64, u64, u64)>,
    last_observation_us: u64,
    generation: Option<u64>,
    failed: bool,
    /// The simulation chain, when the execution mode asks for it.
    flow: Option<FlowHost>,
    /// What the status file reads of this owner.
    tally: Option<Arc<StatusTally>>,
    /// Where the slow memory is written, when a path was given.
    warm: Option<warm::WarmSink>,
    /// Where the day of the conviction and the activity is written.
    day: Option<warm::WarmSink>,
    /// Where the evidence vector is appended every ten seconds.
    evidence_log: Option<crate::evidence_log::EvidenceLog>,
    /// Depth at rest around the price, for that log only.
    resting: v2_direction_host::RestingDepth,
    /// Forced closes the venue published, for that log only.
    closes: v2_direction_host::ForcedCloses,
    /// Every reading against its own day (`entry-flow::conviction`).
    conviction: v2_entry_flow::Conviction,
}

/// Freezes the accepted snapshots and the rolling state and measures them. The receive time of
/// the decision is the latest receive time among what was accepted.
pub(crate) fn measure_snapshots(
    market: &MarketStateSnapshot,
    evidence: &EvidenceSnapshot,
    state: &RollingState,
    settings: &OperationSnapshot,
    exchange_us: u64,
    received_at_us: u64,
) -> Option<Measurement> {
    measure(
        &DecisionInput::freeze_at_event(
            market,
            evidence,
            state,
            exchange_us,
            received_at_us,
            settings,
        )?,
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
            ordered: Ordered::new(&settings),
            applied: None,
            scope_unpublished: false,
            state: RollingState::new(&settings),
            conviction: v2_entry_flow::Conviction::new(settings.direction.conviction),
            settings,
            measure,
            now_us: crate::now_us,
            publish,
            counters,
            last_instant_us: None,
            clock: None,
            last_observation_us: 0,
            generation: None,
            failed: false,
            flow: None,
            tally: None,
            warm: None,
            day: None,
            evidence_log: None,
            resting: v2_direction_host::RestingDepth::default(),
            closes: v2_direction_host::ForcedCloses::default(),
        };
        Some((owner, reader))
    }

    /// The local receive clock used by the adapters and the owner's release/idle checks.
    pub(crate) fn with_clock(mut self, now_us: fn() -> u64) -> Self {
        self.now_us = now_us;
        self
    }

    pub(crate) fn idle_now(&mut self) {
        self.idle((self.now_us)());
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
}

#[cfg(test)]
#[path = "direction_owner_spec.rs"]
pub(crate) mod spec;

#[cfg(test)]
#[path = "direction_interest_spec.rs"]
mod interest_spec;

#[cfg(test)]
#[path = "direction_warm_spec.rs"]
mod warm_spec;

#[cfg(test)]
#[path = "direction_worker_spec.rs"]
mod worker_spec;

#[cfg(test)]
#[path = "direction_flow_spec.rs"]
mod flow_spec;

#[cfg(test)]
#[path = "direction_spot_clock_spec.rs"]
mod spot_clock_spec;

#[cfg(test)]
#[path = "direction_trade_clock_spec.rs"]
mod trade_clock_spec;
