//! The writer: one thread of its own that takes published records from
//! the bounded channel and keeps them. The publisher never waits for it:
//! it publishes with `try_send` and counts what did not fit; the writer
//! counts what it kept and what the store refused. It ends when the
//! publisher goes away.
use std::io;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::Receiver;
use std::thread::{Builder, JoinHandle};

use v2_direction_host::Measurement;

use crate::LogSink;

/// What the writer did, readable from any thread.
#[derive(Debug, Default)]
pub struct WriterCounters {
    /// Records kept.
    pub written: AtomicU64,
    /// Records the store refused; they are lost.
    pub failed: AtomicU64,
}

/// The running writer.
pub struct Writer {
    counters: Arc<WriterCounters>,
    thread: JoinHandle<()>,
}

impl Writer {
    #[must_use]
    pub fn counters(&self) -> Arc<WriterCounters> {
        Arc::clone(&self.counters)
    }

    /// Waits until the publisher is gone and every taken record is kept
    /// or counted as failed.
    pub fn join(self) -> Arc<WriterCounters> {
        let _ = self.thread.join();
        self.counters
    }
}

/// Starts the writer over `records` into `sink`.
///
/// # Errors
/// When the thread cannot be started.
pub fn spawn<S>(records: Receiver<Measurement>, mut sink: S) -> io::Result<Writer>
where
    S: LogSink + Send + 'static,
{
    let counters = Arc::new(WriterCounters::default());
    let shared = Arc::clone(&counters);
    let thread = Builder::new()
        .name("direction-log-writer".into())
        .spawn(move || {
            for record in records {
                let counter = match sink.append_scoped(&record.log(), record.scope()) {
                    Ok(()) => &shared.written,
                    Err(_) => &shared.failed,
                };
                counter.fetch_add(1, Ordering::Relaxed);
            }
        })?;
    Ok(Writer { counters, thread })
}
