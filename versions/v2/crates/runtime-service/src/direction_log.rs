//! The consumer of the published direction records, off the decision
//! path. MEASUREMENT ONLY.
//!
//! With `V2_DIRECTION_LOG_PATH` naming a SQLite file, a writer thread of
//! its own keeps every published record there. Without it the records are
//! only held, as before. Either way the owner never waits: it publishes
//! with `try_send` and counts what did not fit.
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::Ordering;

use v2_direction_store::{SqliteDirectionLog, Writer, WriterCounters, spawn};

use crate::direction_owner::{DirectionCounters, DirectionReader};

/// What became of the published records.
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) enum DirectionLog {
    /// No file was named: the reader is only kept alive.
    Held(DirectionReader),
    /// Startup failed. The disconnected publisher counts each missed sample.
    Suspended(Arc<DirectionCounters>),
    /// A writer keeps them in the named file.
    Written {
        writer: Writer,
        owner: Arc<DirectionCounters>,
    },
}

/// What happened to every record the owner measured.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct LogCounts {
    pub(crate) published: u64,
    /// Did not fit in the bounded channel; never reached the writer.
    pub(crate) dropped: u64,
    pub(crate) written: u64,
    /// Refused by the store.
    pub(crate) failed: u64,
}

/// Starts the consumer of `reader`: a writer into the file at `path`, or
/// nothing when no path is given.
pub(crate) fn keep(
    reader: DirectionReader,
    path: Option<&Path>,
    settings: &v2_operation_settings::SharedOperationSnapshot,
) -> DirectionLog {
    let Some(path) = path else {
        return DirectionLog::Held(reader);
    };
    let DirectionReader { records, counters } = reader;
    let writer = SqliteDirectionLog::open_bounded(path, settings)
        .map_err(|error| std::io::Error::other(format!("{error:?}")))
        .and_then(|store| spawn(records, store));
    match writer {
        Ok(writer) => DirectionLog::Written {
            writer,
            owner: counters,
        },
        Err(error) => {
            eprintln!("direction log suspended at {}: {error}", path.display());
            DirectionLog::Suspended(counters)
        }
    }
}

#[cfg_attr(not(test), allow(dead_code))]
impl DirectionLog {
    /// The counters of the writer; none when the records are only held.
    pub(crate) fn writer_counters(&self) -> Option<Arc<WriterCounters>> {
        match self {
            Self::Held(_) | Self::Suspended(_) => None,
            Self::Written { writer, .. } => Some(writer.counters()),
        }
    }

    pub(crate) fn counts(&self) -> LogCounts {
        let (owner, written, failed) = match self {
            Self::Held(reader) => (&reader.counters, 0, 0),
            Self::Suspended(owner) => (owner, 0, 0),
            Self::Written { writer, owner } => {
                let counters = writer.counters();
                let read = |counter: &std::sync::atomic::AtomicU64| counter.load(Ordering::Acquire);
                (owner, read(&counters.written), read(&counters.failed))
            }
        };
        LogCounts {
            published: owner.published.load(Ordering::Acquire),
            dropped: owner.dropped.load(Ordering::Acquire),
            written,
            failed,
        }
    }

    /// Waits for the writer to keep what it took; the owner must be gone.
    pub(crate) fn finish(self) -> LogCounts {
        match self {
            Self::Held(_) | Self::Suspended(_) => self.counts(),
            Self::Written { writer, owner } => {
                let counters = writer.join();
                LogCounts {
                    published: owner.published.load(Ordering::Acquire),
                    dropped: owner.dropped.load(Ordering::Acquire),
                    written: counters.written.load(Ordering::Acquire),
                    failed: counters.failed.load(Ordering::Acquire),
                }
            }
        }
    }
}

#[cfg(test)]
#[path = "direction_log_spec.rs"]
mod spec;
