//! The thread that gathers the status and replaces the file.
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::thread::{Builder, JoinHandle};
use std::time::Duration;

use v2_operation_settings::OperationSnapshot;

use super::document::{RecordCounts, RouteView, StatusView, WarmUp, render};
use super::intake::IntakeRegistry;
use super::tally::StatusTally;

/// A counter of some other thread, read without waiting.
pub(crate) type Read = Box<dyn Fn() -> u64 + Send>;

/// The four counters of one publisher and its writer.
pub(crate) struct Publisher {
    pub(crate) published: Read,
    pub(crate) dropped: Read,
    pub(crate) written: Read,
    pub(crate) failed: Read,
    pub(crate) failures: Read,
}

impl Publisher {
    fn read(&self) -> RecordCounts {
        RecordCounts {
            published: (self.published)(),
            dropped: (self.dropped)(),
            written: (self.written)(),
            failed: (self.failed)(),
            failures: (self.failures)(),
        }
    }
}

/// Everything the status is gathered from.
pub(crate) struct Sources {
    pub(crate) process_started_us: u64,
    pub(crate) settings: Arc<OperationSnapshot>,
    pub(crate) intake: &'static IntakeRegistry,
    pub(crate) tally: Arc<StatusTally>,
    pub(crate) direction: Publisher,
    pub(crate) rejected: Box<dyn Fn() -> [u64; 3] + Send>,
    /// `None` when the simulation chain is off.
    pub(crate) flow: Option<Publisher>,
    pub(crate) ledger: Option<String>,
}

impl Sources {
    /// The status as of `now_us`, after `write_failures` failed writes.
    pub(crate) fn view(&self, now_us: u64, write_failures: u64) -> StatusView {
        let tally = self.tally.read();
        let observed_us = match (tally.first_event_us, tally.last_event_us) {
            (Some(first), Some(last)) => last.saturating_sub(first),
            _ => 0,
        };
        let (ladder, fusion) = (
            &self.settings.direction.ladder,
            &self.settings.direction.fusion,
        );
        // The context is ready once the rungs the fusion asks for are full.
        let rung = fusion.min_context_rungs.clamp(1, 3) - 1;
        let covers = |window_us: u64| observed_us > window_us;
        StatusView {
            process_started_us: self.process_started_us,
            written_at_us: now_us,
            settings_fingerprint: self.settings.fingerprint(),
            routes: self.intake.each(|route| RouteView {
                name: route.name,
                health: route.monitor.health(),
                reconnects: route.monitor.reconnects(),
                adapters: route.adapters,
                silence_restarts: route.monitor.silence_restarts(),
                queue_drops: route.monitor.drops(),
            }),
            direction: self.direction.read(),
            rejected: (self.rejected)(),
            flow: self.flow.as_ref().map(Publisher::read),
            ledger: self.ledger.clone(),
            warm_up: WarmUp {
                observed_us,
                timing: covers(ladder.timing_slow_us),
                risk: covers(ladder.risk_slow_us),
                thesis: covers(ladder.thesis_us),
                context: covers(ladder.context_us()[rung]),
            },
            tally,
            write_failures,
        }
    }
}

/// Replaces the file at `path` with `text`: written whole beside it and
/// renamed over it, so a reader never sees half a document.
pub(crate) fn replace(path: &Path, text: &str, byte_limit: u64) -> io::Result<()> {
    if text.len() as u64 > byte_limit {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "status exceeds run metadata allowance",
        ));
    }
    let mut beside = path.as_os_str().to_owned();
    beside.push(".tmp");
    let beside = PathBuf::from(beside);
    std::fs::write(&beside, text)?;
    std::fs::rename(&beside, path)
}

/// The running status writer.
pub(crate) struct StatusWriter {
    stop: Arc<AtomicBool>,
    failures: Arc<AtomicU64>,
    thread: Option<JoinHandle<()>>,
}

impl StatusWriter {
    /// Documents that could not be written so far.
    #[cfg_attr(not(test), allow(dead_code))]
    pub(crate) fn failures(&self) -> u64 {
        self.failures.load(Ordering::Relaxed)
    }
}

impl Drop for StatusWriter {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// Longest sleep between two looks at the stop flag.
const NAP: Duration = Duration::from_millis(100);

/// Starts the writer of `sources` into `path`, once per `period`, on the
/// wall clock `now_us`.
pub(crate) fn spawn(
    path: PathBuf,
    period: Duration,
    sources: Sources,
    now_us: fn() -> u64,
) -> io::Result<StatusWriter> {
    let (stop, failures) = (
        Arc::new(AtomicBool::new(false)),
        Arc::new(AtomicU64::new(0)),
    );
    let (stopped, failed) = (Arc::clone(&stop), Arc::clone(&failures));
    let byte_limit = v2_direction_store::metadata_file_limit(sources.settings.retention.run_bytes);
    let thread = Builder::new()
        .name("flow-status-writer".into())
        .spawn(move || {
            while !stopped.load(Ordering::Acquire) {
                let view = sources.view(now_us(), failed.load(Ordering::Relaxed));
                if let Err(error) = sources
                    .tally
                    .publish_run_manifest(view.tally.scope.as_deref())
                {
                    eprintln!(
                        "cannot publish run manifest beside {}: {error}",
                        path.display()
                    );
                }
                if replace(&path, &render(&view), byte_limit).is_err() {
                    failed.fetch_add(1, Ordering::Relaxed);
                }
                let mut slept = Duration::ZERO;
                while slept < period && !stopped.load(Ordering::Acquire) {
                    let nap = NAP.min(period - slept);
                    std::thread::sleep(nap);
                    slept += nap;
                }
            }
        })?;
    Ok(StatusWriter {
        stop,
        failures,
        thread: Some(thread),
    })
}

#[cfg(test)]
#[path = "writer_spec.rs"]
mod spec;
