//! Warm start of the direction owner: its slow memory is written beside
//! the run every half minute, off the worker, and a restart within five
//! minutes resumes from it instead of waiting the context ladder again
//! (`v2_direction_host::Warmth`). With `V2_DIRECTION_WARM_PATH` unset
//! nothing is read or written.
use std::path::{Path, PathBuf};
use std::sync::mpsc::{SyncSender, TrySendError, sync_channel};

use v2_direction_host::{Cold, Warmth};

use super::DirectionOwner;

/// How often the memory is written, in exchange time.
const PERIOD_US: u64 = 30_000_000;
/// The oldest memory a restart resumes from.
pub(crate) const MAX_GAP_US: u64 = 300_000_000;

/// The writing end: one encoding in flight at most, never waited for.
pub(crate) struct WarmSink {
    send: SyncSender<Vec<u8>>,
    next_us: u64,
}

/// Writes `bytes` beside `path` and moves them over it, so a reader never
/// sees half a file.
fn replace(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let partial = path.with_extension("partial");
    std::fs::write(&partial, bytes)?;
    std::fs::rename(&partial, path)
}

impl WarmSink {
    /// A writer thread for `path`.
    pub(crate) fn spawn(path: PathBuf) -> std::io::Result<Self> {
        let (send, receive) = sync_channel::<Vec<u8>>(1);
        std::thread::Builder::new()
            .name("direction-warm".into())
            .spawn(move || {
                for bytes in receive {
                    if let Err(error) = replace(&path, &bytes) {
                        eprintln!(
                            "direction warmth not written at {}: {error}",
                            path.display()
                        );
                    }
                }
            })?;
        Ok(Self { send, next_us: 0 })
    }
}

/// Reads the warmth at `path`; `None` when there is none or it does not decode.
pub(crate) fn read(path: &Path) -> Option<Warmth> {
    Warmth::decode(&std::fs::read(path).ok()?)
}

impl DirectionOwner {
    /// Resumes the empty state from `warmth` at local time `now_us`.
    pub(crate) fn resume(&mut self, warmth: Warmth, now_us: u64) -> Result<usize, Cold> {
        let samples = warmth.samples.len();
        let mids: Vec<(u64, f64)> = warmth
            .samples
            .iter()
            .filter_map(|sample| sample.book.map(|book| (sample.at_us, book.mid)))
            .collect();
        self.state.resume(warmth, now_us, MAX_GAP_US)?;
        if let Some(flow) = self.flow.as_mut() {
            flow.seed_mids(mids);
        }
        Ok(samples)
    }

    /// The owner writing its memory through `sink`.
    pub(crate) fn with_warm_sink(mut self, sink: Option<WarmSink>) -> Self {
        self.warm = sink;
        self
    }

    /// Hands the memory to the writer when a period of exchange time passed.
    pub(crate) fn keep_warm(&mut self, exchange_us: u64) {
        let Some(sink) = self
            .warm
            .as_mut()
            .filter(|sink| exchange_us >= sink.next_us)
        else {
            return;
        };
        sink.next_us = exchange_us.saturating_add(PERIOD_US);
        match sink.send.try_send(self.state.warmth().encode()) {
            Ok(()) | Err(TrySendError::Full(_)) => {}
            Err(TrySendError::Disconnected(_)) => self.warm = None,
        }
    }
}
