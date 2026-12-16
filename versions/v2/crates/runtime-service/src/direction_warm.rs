//! Warm start of the direction owner: its slow memory is written beside
//! the run every half minute, off the worker, and a restart within five
//! minutes resumes from it instead of waiting the context ladder again
//! (`v2_direction_host::Warmth`). With `V2_DIRECTION_WARM_PATH` unset
//! nothing is read or written.
use std::path::{Path, PathBuf};
use std::sync::mpsc::{SyncSender, TrySendError, sync_channel};

use v2_direction_host::{Cold, Warmth};

use super::DirectionOwner;
use crate::entry_flow_host::FlowHost;

/// How often the memory is written, in exchange time.
const PERIOD_US: u64 = 30_000_000;
/// How often the day memory is written: it is larger and a restart loses
/// at most this much of a day.
const DAY_PERIOD_US: u64 = 300_000_000;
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
    // `direction.warm` and `direction.day` must not share one partial file.
    let mut partial = path.as_os_str().to_owned();
    partial.push(".partial");
    let partial = PathBuf::from(partial);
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

/// The day memory beside the warmth at `path`.
pub(crate) fn day_path(path: &Path) -> PathBuf {
    path.with_extension("day")
}

/// Reads the day memory at `path`; `None` when there is none or it does
/// not decode.
pub(crate) fn read_day(path: &Path) -> Option<v2_entry_flow::DayMemory> {
    v2_entry_flow::DayMemory::decode(&std::fs::read_to_string(path).ok()?)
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

    /// Resumes the day of the conviction and the activity from `memory`.
    pub(crate) fn resume_day(&mut self, memory: v2_entry_flow::DayMemory) {
        self.conviction.resume(memory.readings, memory.sizes);
        if let Some(flow) = self.flow.as_mut() {
            flow.resume_activity(memory.sigma);
        }
    }

    /// The owner appending its evidence vector through `log`.
    pub(crate) fn with_evidence_log(
        mut self,
        log: Option<crate::evidence_log::EvidenceLog>,
    ) -> Self {
        self.evidence_log = log;
        self
    }

    /// Offers the evidence vector of `at_us` to the log.
    pub(crate) fn log_evidence(
        &mut self,
        at_us: u64,
        mid: Option<f64>,
        vector: &[v2_direction_host::Reading],
    ) {
        let Some(log) = self.evidence_log.as_mut().filter(|log| log.due(at_us)) else {
            return;
        };
        // The depth at rest and the forced closes go to the log and never
        // to the conviction.
        let mut vector = vector.to_vec();
        vector.extend(self.resting.take());
        vector.extend(self.closes.take());
        if !log.offer(at_us, mid, &vector) {
            self.evidence_log = None;
        }
    }

    /// Keeps the depth at rest of an accepted event, for the log alone.
    pub(crate) fn note_resting(
        &mut self,
        event: &v2_runtime_core::MarketEvent,
        market: &v2_runtime_core::MarketStateSnapshot,
        valid: v2_runtime_core::BookValidity,
    ) {
        use v2_runtime_core::MarketEvent;
        if self.evidence_log.is_none() {
            return;
        }
        match event {
            MarketEvent::AggressorTrade(trade) => self.resting.traded(
                trade.price,
                trade.quote_notional(),
                trade.side == v2_runtime_core::AggressorSide::Buy,
            ),
            _ if valid != v2_runtime_core::BookValidity::Valid => self.resting.interrupt(),
            MarketEvent::Depth(_) | MarketEvent::DepthSnapshot(_) => self.resting.book(market),
            _ => {}
        }
    }

    /// The owner writing its day memory through `sink`.
    pub(crate) fn with_day_sink(mut self, sink: Option<WarmSink>) -> Self {
        self.day = sink;
        self
    }

    /// Hands the day memory to its writer when its period passed.
    fn keep_day(&mut self, exchange_us: u64) {
        let Some(sink) = self.day.as_mut().filter(|sink| exchange_us >= sink.next_us) else {
            return;
        };
        sink.next_us = exchange_us.saturating_add(DAY_PERIOD_US);
        let (readings, sizes) = self.conviction.day();
        let sigma = self
            .flow
            .as_ref()
            .map(FlowHost::activity_day)
            .unwrap_or_default();
        let memory = v2_entry_flow::DayMemory {
            readings,
            sizes,
            sigma,
        };
        match sink.send.try_send(memory.encode().into_bytes()) {
            Ok(()) | Err(TrySendError::Full(_)) => {}
            Err(TrySendError::Disconnected(_)) => self.day = None,
        }
    }

    /// Hands the memory to the writer when a period of exchange time passed.
    pub(crate) fn keep_warm(&mut self, exchange_us: u64) {
        self.keep_day(exchange_us);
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
