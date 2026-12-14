//! Host of the simulation chain on the direction owner. MEASUREMENT ONLY.
//! Accepted observations borrow canonical depth. The writer owns scoped recovery and
//! durable transitions. An outstanding write fences new decisions while supervision continues.
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, SyncSender, sync_channel};

use v2_entry_flow::{
    Book, EntryFlow, FlowRecord, Instant, LedgerStart, StartError, Verdict, start,
};

use v2_execution_port::{ExecutionPort, ShadowExecution};
use v2_execution_store::FlowMessage;
use v2_operation_settings::OperationSnapshot;
use v2_risk_simulation::OpenState;
use v2_runtime_core::{BookValidity, MarketStateSnapshot, spread_bps};

use crate::flow_status::StatusTally;

#[path = "entry_flow_authority.rs"]
mod authority;
use authority::{Binding, PendingTransition};

/// What the host did, readable from any thread.
#[derive(Default)]
pub(crate) struct FlowCounters {
    pub(crate) published: AtomicU64,
    /// Messages the writer was too slow to take.
    pub(crate) dropped: AtomicU64,
    /// Recovery, transition and chain failures that fence this optional host.
    pub(crate) failures: AtomicU64,
}

/// The reading end: what the chain published and the counters.
pub(crate) struct FlowReader {
    pub(super) clean_shutdown: Arc<AtomicBool>,
    pub(crate) messages: Receiver<FlowMessage>,
    pub(crate) counters: Arc<FlowCounters>,
}

pub(crate) struct FlowHost {
    flow: EntryFlow<ShadowExecution>,
    /// Midpoints a warm start seeded the chain with, kept to seed again
    /// a chain the store's recovery rebuilds.
    seed: Vec<(u64, f64)>,
    publish: SyncSender<FlowMessage>,
    counters: Arc<FlowCounters>,
    failed: bool,
    scope: Option<Arc<str>>,
    clean_shutdown: Arc<AtomicBool>,
    binding: Binding,
    pending: Option<PendingTransition>,
    closing: Option<PendingTransition>,
    /// Exchange time between two saves of the open position.
    heartbeat_us: u64,
    stale_after_us: u64,
    /// Exchange time of its last save.
    saved_us: u64,
    /// What the status file reads of the chain.
    tally: Option<Arc<StatusTally>>,
}

/// A zero-copy economic view of the canonical sides at the local observation clock.
fn observation_book(
    market: &MarketStateSnapshot,
    received: u64,
    stale_after: u64,
) -> Option<Book<'_>> {
    let age_us = received.checked_sub(market.last_receive_time_us)?;
    if v2_runtime_core::book_validity_at(market, received, stale_after) != BookValidity::Valid {
        return None;
    }
    let (bid, ask) = (market.bids.first()?.price, market.asks.first()?.price);
    let spread_bps = spread_bps(bid, ask).ok().filter(|_| bid < ask)?;
    Some(Book {
        mid: (bid + ask) / 2.0,
        spread_bps,
        age_us,
        bids: &market.bids,
        asks: &market.asks,
    })
}

impl FlowHost {
    /// The host and its reader, continuing `resumed` when a previous
    /// process left a position open; `None` unless both modes ask for it.
    pub(crate) fn start(
        settings: Arc<OperationSnapshot>,
        now_us: u64,
        resumed: Option<&OpenState>,
        ledger: &LedgerStart,
    ) -> Result<Option<(Self, FlowReader)>, StartError> {
        let capacity = settings.direction.host.log_capacity;
        let stale_after_us = settings.intake.book_stale_after_us;
        let heartbeat_us = settings.execution.heartbeat_us;
        let Some(flow) = start(settings, now_us, resumed, ledger)? else {
            return Ok(None);
        };
        let (publish, messages) = sync_channel(capacity);
        let counters = Arc::new(FlowCounters::default());
        let clean_shutdown = Arc::new(AtomicBool::new(false));
        let reader = FlowReader {
            clean_shutdown: Arc::clone(&clean_shutdown),
            messages,
            counters: Arc::clone(&counters),
        };
        let host = Self {
            flow,
            seed: Vec::new(),
            publish,
            counters,
            failed: false,
            scope: None,
            clean_shutdown,
            binding: Binding::Local,
            pending: None,
            closing: None,
            heartbeat_us,
            stale_after_us,
            saved_us: resumed.map_or(now_us, |state| state.last_seen_us),
            tally: None,
        };
        Ok(Some((host, reader)))
    }

    /// Seeds the chain's volatility window from a warm start.
    pub(crate) fn seed_mids(&mut self, mids: Vec<(u64, f64)>) {
        self.flow.seed_mids(mids.iter().copied());
        self.seed = mids;
    }

    /// Midpoints a warm start seeded the chain with.
    #[cfg(test)]
    pub(crate) fn seeded(&self) -> usize {
        self.seed.len()
    }

    pub(crate) fn has_open_position(&self) -> bool {
        self.flow.port().has_open_position()
    }

    /// One accepted event: the open position and the virtual paths see
    /// the market as it stands.
    #[cfg(test)]
    pub(crate) fn observe(&mut self, market: &MarketStateSnapshot) {
        self.observe_at(
            market,
            market.last_exchange_time_us,
            market.last_receive_time_us,
            None,
        );
    }

    pub(crate) fn observe_at(
        &mut self,
        market: &MarketStateSnapshot,
        exchange: u64,
        received: u64,
        trade: Option<f64>,
    ) {
        if !self.can_observe() {
            return;
        }
        let book = observation_book(market, received, self.stale_after_us);
        self.run(|flow| {
            if book.is_some()
                && let Some(price) = trade
            {
                flow.traded(exchange, price);
            }
            flow.observe(exchange, book.as_ref())
        });
        self.beat(exchange);
    }

    pub(crate) fn interrupt_generation(&mut self, now_us: u64) {
        if !self.can_observe() {
            return;
        }
        self.run(|flow| flow.interrupt_generation(now_us));
        self.beat(now_us);
    }

    pub(crate) fn blind(&mut self, exchange: u64) {
        if !self.can_observe() {
            return;
        }
        self.run(|flow| flow.observe(exchange, None));
        self.beat(exchange);
    }

    /// One aggressor trade: the resting entries being measured see it.
    pub(crate) fn traded(&mut self, now_us: u64, price: f64) {
        if !self.can_observe() {
            return;
        }
        self.run(|flow| {
            flow.traded(now_us, price);
            Vec::new()
        });
    }

    /// One decision instant of the direction layer.
    #[cfg(test)]
    pub(crate) fn decide(&mut self, instant: &Instant, market: &MarketStateSnapshot) {
        self.decide_at(instant, None, None, market, market.last_receive_time_us);
    }

    pub(crate) fn decide_at(
        &mut self,
        instant: &Instant,
        conviction: Option<v2_entry_flow::ConvictionReading>,
        risk: Option<f64>,
        market: &MarketStateSnapshot,
        received: u64,
    ) {
        let book = observation_book(market, received, self.stale_after_us);
        if let Some(book) = book
            && self.ready()
        {
            self.run(|flow| {
                flow.set_conviction(conviction, risk);
                flow.decide(instant, &book)
            });
        }
    }

    /// How much the price moves now, as the chain last read it.
    pub(crate) fn activity(&self) -> Option<v2_entry_flow::ActivityReading> {
        self.flow.activity()
    }

    /// The activity's day, for the day memory.
    pub(crate) fn activity_day(&self) -> v2_entry_flow::Samples {
        self.flow.activity_day()
    }

    /// Resumes the activity's day a previous process kept.
    pub(crate) fn resume_activity(&mut self, sigma: v2_entry_flow::Samples) {
        self.flow.resume_activity(sigma);
    }

    /// Offer a heartbeat once the interval since the last durable save has elapsed.
    fn beat(&mut self, now_us: u64) {
        if self.failed
            || self.pending.is_some()
            || now_us.saturating_sub(self.saved_us) < self.heartbeat_us
        {
            return;
        }
        if let Some(state) = self.flow.port().open_position() {
            self.transition(state.last_seen_us, None, Some(state));
        }
    }

    // Recovery and fatal errors gate every step. After binding, observations can
    // close the existing position, but only decide_at can open a new one.
    fn can_observe(&mut self) -> bool {
        self.ready() || (!self.failed && self.pending.is_some())
    }

    fn run(&mut self, step: impl FnOnce(&mut EntryFlow<ShadowExecution>) -> Vec<FlowRecord>) {
        let flow = &mut self.flow;
        let Ok(records) = catch_unwind(AssertUnwindSafe(|| step(flow))) else {
            self.fence(4);
            return;
        };
        for record in records {
            // The slot follows the position: kept when it opens, emptied
            // when it closes.
            let position = match &record {
                FlowRecord::Candidate(candidate) if candidate.verdict == Verdict::Opened => {
                    Some(self.flow.port().open_position())
                }
                FlowRecord::Trade(_) => Some(None),
                _ => None,
            };
            if let Some(tally) = &self.tally {
                tally.record(&record);
            }
            if let Some(position) = position {
                let at = match &record {
                    FlowRecord::Candidate(c) => c.at_us,
                    FlowRecord::Trade(t) => t.closed_at_us,
                    _ => unreachable!(),
                };
                self.transition(at, Some(record), position);
            } else {
                self.send(FlowMessage::Record(record));
            }
        }
        if let Some(tally) = &self.tally {
            tally.position(self.flow.port().has_open_position());
        }
    }

    fn send(&self, message: FlowMessage) {
        let counter = match self.publish.try_send(message) {
            Ok(()) => &self.counters.published,
            Err(_) => &self.counters.dropped,
        };
        counter.fetch_add(1, Ordering::Relaxed);
    }
}

#[cfg(test)]
#[path = "entry_flow_host_spec.rs"]
pub(crate) mod spec;
