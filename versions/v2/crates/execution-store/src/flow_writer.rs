//! The writer of the simulation chain: one thread of its own that takes
//! what the chain published from a bounded channel and keeps it. The
//! chain never waits for it: it publishes with `try_send` and counts
//! what did not fit. The writer ends when the publisher goes away.
use std::io;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::Receiver;
use std::thread::{Builder, JoinHandle};

use v2_entry_flow::FlowRecord;
use v2_risk_simulation::OpenState;

use crate::FlowSink;

/// What the chain hands to the writer.
#[derive(Clone, Debug, PartialEq)]
pub enum FlowMessage {
    Record(FlowRecord),
    /// The open position changed: the one now open, or none.
    Position(Option<OpenState>),
}

/// What the writer did, readable from any thread.
#[derive(Debug, Default)]
pub struct FlowCounters {
    pub written: AtomicU64,
    /// Messages the store refused; they are lost.
    pub failed: AtomicU64,
}

/// The running writer.
pub struct FlowWriter {
    counters: Arc<FlowCounters>,
    thread: JoinHandle<()>,
}

impl FlowWriter {
    #[must_use]
    pub fn counters(&self) -> Arc<FlowCounters> {
        Arc::clone(&self.counters)
    }

    /// Waits until the publisher is gone and every taken message is kept
    /// or counted as failed.
    pub fn join(self) -> Arc<FlowCounters> {
        let _ = self.thread.join();
        self.counters
    }
}

/// Starts the writer over `messages` into `sink`.
///
/// # Errors
/// When the thread cannot be started.
pub fn spawn<S>(messages: Receiver<FlowMessage>, mut sink: S) -> io::Result<FlowWriter>
where
    S: FlowSink + Send + 'static,
{
    let counters = Arc::new(FlowCounters::default());
    let shared = Arc::clone(&counters);
    let thread = Builder::new()
        .name("entry-flow-writer".into())
        .spawn(move || {
            for message in messages {
                let kept = match &message {
                    FlowMessage::Record(record) => sink.append(record),
                    FlowMessage::Position(state) => sink.position(state.as_ref()),
                };
                let counter = match kept {
                    Ok(()) => &shared.written,
                    Err(_) => &shared.failed,
                };
                counter.fetch_add(1, Ordering::Relaxed);
            }
        })?;
    Ok(FlowWriter { counters, thread })
}
