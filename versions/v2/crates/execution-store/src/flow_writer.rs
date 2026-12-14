//! The writer of the simulation chain: one thread of its own that takes
//! what the chain published from a bounded channel and keeps it. The
//! chain never waits for it: it publishes with `try_send` and counts
//! what did not fit. The writer ends when the publisher goes away.
use std::io;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::Receiver;
use std::thread::{Builder, JoinHandle};

use v2_entry_flow::FlowRecord;
use v2_risk_simulation::OpenState;

use crate::FlowSink;

/// Result of a writer-verified, exclusively leased Shadow recovery.
pub type Recovery = Result<(Option<OpenState>, v2_entry_flow::LedgerStart), crate::StoreError>;

/// What the chain hands to the writer.
#[derive(Clone, Debug)]
pub enum FlowMessage {
    /// Bind an empty run on the writer before allowing any simulated openings.
    Bind(Arc<str>, u64, std::sync::mpsc::SyncSender<Recovery>),
    /// The writer acknowledges only after SQLite commits.
    Transition {
        scope: Arc<str>,
        record: Option<FlowRecord>,
        position: Option<OpenState>,
        ack: std::sync::mpsc::SyncSender<bool>,
    },
    /// A clean producer shutdown follows all its authoritative work.
    Finish,
    Record(FlowRecord),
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
    thread: Option<JoinHandle<()>>,
}

impl FlowWriter {
    /// A fenced optional lane with no running writer after the database could not open.
    #[must_use]
    pub fn unavailable() -> Self {
        Self {
            counters: Arc::default(),
            thread: None,
        }
    }

    #[must_use]
    pub fn counters(&self) -> Arc<FlowCounters> {
        Arc::clone(&self.counters)
    }

    /// Waits until the publisher is gone and every taken message is kept
    /// or counted as failed.
    pub fn join(self) -> Arc<FlowCounters> {
        if let Some(thread) = self.thread {
            let _ = thread.join();
        }
        self.counters
    }
}

enum Authority {
    Unbound,
    Leased(Arc<str>),
    Fenced,
}

fn unavailable() -> crate::StoreError {
    crate::StoreError::Database("Shadow writer lacks authority for this message".into())
}

fn authoritative(record: &FlowRecord) -> bool {
    matches!(record, FlowRecord::Trade(_))
        || matches!(record, FlowRecord::Candidate(c) if c.verdict == v2_entry_flow::Verdict::Opened)
}

/// Starts the writer over `messages` into `sink`.
///
/// # Errors
/// When the thread cannot be started.
pub fn spawn<S>(messages: Receiver<FlowMessage>, sink: S) -> io::Result<FlowWriter>
where
    S: FlowSink + Send + 'static,
{
    FlowWriter::spawn_with_shutdown(messages, sink, Arc::default())
}

impl FlowWriter {
    /// Starts a writer with a reserved clean-shutdown signal. The producer may set
    /// it only after sending every authoritative transition. The writer drains the
    /// queue and verifies its own commit results before releasing the lease.
    pub fn spawn_with_shutdown<S: FlowSink + Send + 'static>(
        messages: Receiver<FlowMessage>,
        mut sink: S,
        clean_shutdown: Arc<AtomicBool>,
    ) -> io::Result<Self> {
        let counters = Arc::new(FlowCounters::default());
        let shared = Arc::clone(&counters);
        let thread = Builder::new()
            .name("entry-flow-writer".into())
            .spawn(move || {
                let mut authority = Authority::Unbound;
                for message in messages {
                    let kept = match message {
                        FlowMessage::Bind(scope, now, reply) => {
                            let facts = match authority {
                                Authority::Unbound => sink.acquire(&scope, now),
                                _ => Err(unavailable()),
                            };
                            authority = if matches!(
                                facts,
                                Ok((_, v2_entry_flow::LedgerStart::Restored(_)))
                            ) {
                                Authority::Leased(scope)
                            } else {
                                Authority::Fenced
                            };
                            let result = facts.as_ref().map(|_| ()).map_err(Clone::clone);
                            if let Err(error) = &result {
                                eprintln!("Shadow recovery fenced: {error:?}");
                            }
                            let _ = reply.try_send(facts);
                            result
                        }
                        FlowMessage::Transition {
                            scope,
                            record,
                            position,
                            ack,
                        } => {
                            let result = match &authority {
                                Authority::Leased(key) if key == &scope => {
                                    sink.transition(&scope, record.as_ref(), position.as_ref())
                                }
                                _ => Err(unavailable()),
                            };
                            if let Err(error) = &result {
                                eprintln!("Shadow transition failed: {error:?}");
                                authority = Authority::Fenced;
                            }
                            let _ = ack.try_send(result.is_ok());
                            result
                        }
                        FlowMessage::Finish => {
                            let release = matches!(authority, Authority::Leased(_));
                            authority = Authority::Fenced;
                            if release { sink.lease(false) } else { Ok(()) }
                        }
                        FlowMessage::Record(record) => {
                            if matches!(authority, Authority::Leased(_)) && !authoritative(&record)
                            {
                                sink.append(&record)
                            } else {
                                Err(unavailable())
                            }
                        }
                    };
                    let counter = match kept {
                        Ok(()) => &shared.written,
                        Err(_) => &shared.failed,
                    };
                    counter.fetch_add(1, Ordering::Relaxed);
                }
                if matches!(authority, Authority::Leased(_))
                    && clean_shutdown.load(Ordering::Acquire)
                {
                    let counter = if sink.lease(false).is_ok() {
                        &shared.written
                    } else {
                        &shared.failed
                    };
                    counter.fetch_add(1, Ordering::Relaxed);
                }
            })?;
        Ok(FlowWriter {
            counters,
            thread: Some(thread),
        })
    }
}
