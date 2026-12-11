//! Host of the simulation chain on the direction owner. MEASUREMENT ONLY.
//!
//! It exists only with `direction.mode = measure` and `execution.mode =
//! shadow`; `real` stops the start with "real execution disabled". It
//! runs after acceptance, on the evidence worker, reads the accepted
//! market snapshot through a shared reference and hands what the chain
//! produced to a bounded channel with `try_send`: a slow or dead store
//! costs records, counted, and never time. A chain that panics is
//! switched off; the direction owner and the worker go on.
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, SyncSender, sync_channel};

use v2_entry_flow::{
    Book, EntryFlow, FlowRecord, Instant, LedgerStart, StartError, Verdict, start,
};
use v2_execution_economics::BookLevel;
use v2_execution_port::{ExecutionPort, ShadowExecution};
use v2_execution_store::FlowMessage;
use v2_operation_settings::OperationSnapshot;
use v2_risk_simulation::OpenState;
use v2_runtime_core::{BookValidity, MarketStateSnapshot, spread_bps};

use crate::flow_status::StatusTally;

/// Levels of each side the chain prices an entry or an exit against.
const LEVELS: usize = 50;

/// What the host did, readable from any thread.
#[derive(Default)]
pub(crate) struct FlowCounters {
    pub(crate) published: AtomicU64,
    /// Messages the writer was too slow to take.
    pub(crate) dropped: AtomicU64,
    /// Panics of the chain; the first one switches it off.
    pub(crate) failures: AtomicU64,
}

/// The reading end: what the chain published and the counters.
pub(crate) struct FlowReader {
    pub(crate) messages: Receiver<FlowMessage>,
    pub(crate) counters: Arc<FlowCounters>,
}

pub(crate) struct FlowHost {
    flow: EntryFlow<ShadowExecution>,
    publish: SyncSender<FlowMessage>,
    counters: Arc<FlowCounters>,
    failed: bool,
    /// Exchange time between two saves of the open position.
    heartbeat_us: u64,
    /// Exchange time of its last save.
    saved_us: u64,
    /// What the status file reads of the chain.
    tally: Option<Arc<StatusTally>>,
}

/// The valid book of `market` at `now_us`, with owned levels.
struct OwnedBook {
    mid: f64,
    spread_bps: f64,
    age_us: u64,
    bids: Vec<BookLevel>,
    asks: Vec<BookLevel>,
}

impl OwnedBook {
    fn of(market: &MarketStateSnapshot, now_us: u64) -> Option<Self> {
        if market.validity != BookValidity::Valid {
            return None;
        }
        let (bid, ask) = (market.bids.first()?.price, market.asks.first()?.price);
        let spread_bps = spread_bps(bid, ask).ok().filter(|_| bid < ask)?;
        let side = |levels: &[v2_runtime_core::BookLevel]| {
            let level = |level: &v2_runtime_core::BookLevel| BookLevel {
                price: level.price,
                quantity: level.quantity,
            };
            levels.iter().take(LEVELS).map(level).collect()
        };
        Some(Self {
            mid: (bid + ask) / 2.0,
            spread_bps,
            age_us: now_us.saturating_sub(market.last_exchange_time_us),
            bids: side(&market.bids),
            asks: side(&market.asks),
        })
    }

    fn view(&self) -> Book<'_> {
        Book {
            mid: self.mid,
            spread_bps: self.spread_bps,
            age_us: self.age_us,
            bids: &self.bids,
            asks: &self.asks,
        }
    }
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
        let heartbeat_us = settings.execution.heartbeat_us;
        let Some(flow) = start(settings, now_us, resumed, ledger)? else {
            return Ok(None);
        };
        let (publish, messages) = sync_channel(capacity);
        let counters = Arc::new(FlowCounters::default());
        let reader = FlowReader {
            messages,
            counters: Arc::clone(&counters),
        };
        let host = Self {
            flow,
            publish,
            counters,
            failed: false,
            heartbeat_us,
            saved_us: resumed.map_or(now_us, |state| state.last_seen_us),
            tally: None,
        };
        Ok(Some((host, reader)))
    }

    /// The host leaving its counts for the status file.
    pub(crate) fn with_tally(mut self, tally: Arc<StatusTally>) -> Self {
        tally.position(self.has_open_position());
        self.tally = Some(tally);
        self
    }

    pub(crate) fn has_open_position(&self) -> bool {
        self.flow.port().has_open_position()
    }

    /// One accepted event: the open position and the virtual paths see
    /// the market as it stands.
    pub(crate) fn observe(&mut self, market: &MarketStateSnapshot) {
        let now_us = market.last_exchange_time_us;
        self.run(|flow| {
            let book = OwnedBook::of(market, now_us);
            flow.observe(now_us, book.as_ref().map(OwnedBook::view).as_ref())
        });
        self.beat(now_us);
    }

    /// One aggressor trade: the resting entries being measured see it.
    pub(crate) fn traded(&mut self, now_us: u64, price: f64) {
        self.run(|flow| {
            flow.traded(now_us, price);
            Vec::new()
        });
    }

    /// One decision instant of the direction layer.
    pub(crate) fn decide(&mut self, instant: &Instant, market: &MarketStateSnapshot) {
        self.run(|flow| {
            let Some(book) = OwnedBook::of(market, instant.at_us) else {
                return Vec::new();
            };
            flow.decide(instant, &book.view())
        });
    }

    /// Saves the open position when a heartbeat has passed since its
    /// last save, so a crash loses at most one period of what it saw.
    fn beat(&mut self, now_us: u64) {
        if self.failed || now_us.saturating_sub(self.saved_us) < self.heartbeat_us {
            return;
        }
        if let Some(state) = self.flow.port().open_position() {
            self.saved_us = now_us;
            self.send(FlowMessage::Position(Some(state)));
        }
    }

    fn run(&mut self, step: impl FnOnce(&mut EntryFlow<ShadowExecution>) -> Vec<FlowRecord>) {
        if self.failed {
            return;
        }
        let flow = &mut self.flow;
        let Ok(records) = catch_unwind(AssertUnwindSafe(|| step(flow))) else {
            self.failed = true;
            self.counters.failures.fetch_add(1, Ordering::Relaxed);
            return;
        };
        for record in records {
            // The slot follows the position: kept when it opens, emptied
            // when it closes.
            let position = match &record {
                FlowRecord::Candidate(candidate) if candidate.verdict == Verdict::Opened => {
                    self.saved_us = candidate.at_us;
                    Some(self.flow.port().open_position())
                }
                FlowRecord::Trade(_) => Some(None),
                _ => None,
            };
            if let Some(tally) = &self.tally {
                tally.record(&record);
            }
            self.send(FlowMessage::Record(record));
            if let Some(position) = position {
                self.send(FlowMessage::Position(position));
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
