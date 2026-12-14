//! One optional load/result reservation; poll/drop never wait for source I/O.
use crate::{ArtifactByteReader, decode_artifact, worker};
use std::{
    io::Read,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering},
        mpsc::{self, Receiver, TryRecvError},
    },
    time::{Duration, Instant},
};
use v2_analysis_contracts::*;
use v2_market_analysis::PreparedBaseline;
use v2_runtime_core::{SessionState, SharedSettingsSnapshot, UnixMicros};
pub const ARTIFACT_LOAD_TIMEOUT: Duration = Duration::from_millis(500);
pub const ARTIFACT_LOAD_RESERVE: usize = 2 * 1024 * 1024;
static RESERVED: AtomicUsize = AtomicUsize::new(0);
struct Reservation;
impl Drop for Reservation {
    fn drop(&mut self) {
        RESERVED.store(0, Ordering::Release);
    }
}
pub fn artifact_loader_busy() -> bool {
    RESERVED.load(Ordering::Acquire) != 0
}
/// Whole active reservation, or the bounded persistent-worker idle stack/control reserve.
pub fn artifact_loader_reserved_bytes() -> usize {
    RESERVED
        .load(Ordering::Acquire)
        .max(if worker::initialized() {
            worker::IDLE_RESERVE
        } else {
            0
        })
}
#[derive(Debug)]
pub enum ArtifactLoadPoll {
    Pending,
    Complete(Result<Arc<PreparedBaseline>, ArtifactError>),
}
pub struct ArtifactLoadHandle {
    result: Option<Receiver<Result<Arc<PreparedBaseline>, ArtifactError>>>,
    cancelled: Arc<AtomicBool>,
    ready: Arc<AtomicBool>,
    settings: Option<SharedSettingsSnapshot>,
    started: Instant,
    deadline: Instant,
    as_of_us: UnixMicros,
    terminal: bool,
    reservation: Option<Arc<Reservation>>,
}
impl ArtifactLoadHandle {
    pub fn is_ready(&self) -> bool {
        !self.terminal
            && !self.cancelled.load(Ordering::Acquire)
            && self.ready.load(Ordering::Acquire)
    }
    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::Release);
    }
    fn finish(&mut self, result: Result<Arc<PreparedBaseline>, ArtifactError>) -> ArtifactLoadPoll {
        self.terminal = true;
        self.cancel();
        self.result = None;
        self.settings = None;
        self.reservation = None;
        ArtifactLoadPoll::Complete(result)
    }
    pub fn poll(
        &mut self,
        current: &SharedSettingsSnapshot,
        session: SessionState,
        as_of: UnixMicros,
        now: Instant,
    ) -> ArtifactLoadPoll {
        if self.terminal {
            return ArtifactLoadPoll::Complete(Err(ArtifactError::Consumed));
        }
        if session != SessionState::Closed {
            return self.finish(Err(ArtifactError::SessionOpen));
        }
        if self
            .settings
            .as_ref()
            .is_none_or(|s| !Arc::ptr_eq(s, current))
        {
            return self.finish(Err(InputReason::ForeignSettings.into()));
        }
        if now < self.started || as_of < self.as_of_us {
            return self.finish(Err(InputReason::FutureInput.into()));
        }
        if self.cancelled.load(Ordering::Acquire) {
            return self.finish(Err(ArtifactError::Cancelled));
        }
        if now >= self.deadline {
            return self.finish(Err(ArtifactError::TimedOut));
        }
        match self.result.as_ref().unwrap().try_recv() {
            Ok(value) => {
                let value = value.and_then(|a| {
                    a.validate_at(current, as_of)?;
                    Ok(a)
                });
                self.finish(value)
            }
            Err(TryRecvError::Empty) => ArtifactLoadPoll::Pending,
            Err(TryRecvError::Disconnected) => self.finish(Err(ArtifactError::WorkerFailed)),
        }
    }
}
impl Drop for ArtifactLoadHandle {
    fn drop(&mut self) {
        self.cancel();
    }
}
pub fn start_artifact_reader<R: ArtifactByteReader>(
    reader: R,
    request: ArtifactLoadRequest,
) -> Result<ArtifactLoadHandle, ArtifactError> {
    let bytes = reader
        .requested_owned_bytes()
        .ok_or(InputReason::Capacity)?;
    start_factory(move || Ok(reader), bytes, request)
}
pub(crate) fn start_factory<F, R>(
    factory: F,
    source_bytes: usize,
    request: ArtifactLoadRequest,
) -> Result<ArtifactLoadHandle, ArtifactError>
where
    F: FnOnce() -> Result<R, ArtifactError> + Send + 'static,
    R: Read + Send + 'static,
{
    let bytes = request
        .validate_boundary()?
        .saturating_add(source_bytes)
        .saturating_add(ARTIFACT_LOAD_RESERVE);
    if bytes > request.available_bytes.min(ANALYSIS_TOTAL_BYTES) {
        return Err(InputReason::Capacity.into());
    }
    if RESERVED
        .compare_exchange(0, bytes, Ordering::AcqRel, Ordering::Acquire)
        .is_err()
    {
        return Err(ArtifactError::Busy);
    }
    let reservation = Arc::new(Reservation);
    let worker_reservation = reservation.clone();
    let started = Instant::now();
    let deadline = started + ARTIFACT_LOAD_TIMEOUT;
    let (tx, rx) = mpsc::sync_channel(1);
    let cancelled = Arc::new(AtomicBool::new(false));
    let worker_cancelled = cancelled.clone();
    let ready = Arc::new(AtomicBool::new(false));
    let worker_ready = ready.clone();
    let settings = request.settings.clone();
    let as_of_us = request.as_of_us;
    worker::submit(Box::new(move || {
        let _reservation = worker_reservation;
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            if worker_cancelled.load(Ordering::Acquire) {
                return Err(ArtifactError::Cancelled);
            }
            if Instant::now() >= deadline {
                return Err(ArtifactError::TimedOut);
            }
            let bytes = crate::source::read_artifact(factory()?, &worker_cancelled, deadline)?;
            if Instant::now() >= deadline {
                return Err(ArtifactError::TimedOut);
            }
            let decoded = decode_artifact(&bytes, &request);
            if worker_cancelled.load(Ordering::Acquire) {
                return Err(ArtifactError::Cancelled);
            }
            if Instant::now() >= deadline {
                return Err(ArtifactError::TimedOut);
            }
            decoded
        }))
        .unwrap_or(Err(ArtifactError::WorkerFailed));
        drop(request);
        if !worker_cancelled.load(Ordering::Acquire) && tx.try_send(result).is_ok() {
            worker_ready.store(true, Ordering::Release);
        }
    }))?;
    Ok(ArtifactLoadHandle {
        result: Some(rx),
        cancelled,
        ready,
        settings: Some(settings),
        started,
        deadline,
        as_of_us,
        terminal: false,
        reservation: Some(reservation),
    })
}
