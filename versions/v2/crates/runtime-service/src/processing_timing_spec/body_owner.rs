//! Opt-in TEST-ONLY actual-body witness; no lock is held across owner work.
use super::actual_owner;
use std::sync::{
    Arc, Mutex, OnceLock,
    atomic::{AtomicBool, AtomicU64, Ordering},
};
use v2_market_observation::{TypedObservation, continuation::ProcessingClock};
use v2_runtime_core::SharedSettingsSnapshot;
#[path = "body_owner/logic.rs"]
mod logic;
#[path = "body_owner/types.rs"]
mod types;
use logic::State;
pub(crate) use types::*;
struct Recorder {
    state: Mutex<State>,
    busy: AtomicU64,
    poisoned: AtomicBool,
    saturated: AtomicBool,
}
static CONTEXT: OnceLock<Recorder> = OnceLock::new();
pub(crate) const STORAGE_BYTES: usize = std::mem::size_of::<OnceLock<Recorder>>();
pub(crate) fn configure(settings: SharedSettingsSnapshot) -> bool {
    CONTEXT.set(Recorder::new(settings)).is_ok()
}
fn clock_point() -> Point {
    Point {
        at_us: actual_owner::now(),
        cpu_us: actual_owner::cpu_now(),
    }
}
impl Recorder {
    fn new(settings: SharedSettingsSnapshot) -> Self {
        Self {
            state: Mutex::new(State::new(settings)),
            busy: AtomicU64::new(0),
            poisoned: AtomicBool::new(false),
            saturated: AtomicBool::new(false),
        }
    }
    fn with<T>(&self, operation: impl FnOnce(&mut State) -> T) -> Option<T> {
        match self.state.try_lock() {
            Ok(mut state) => Some(operation(&mut state)),
            Err(error) => {
                if matches!(error, std::sync::TryLockError::Poisoned(_)) {
                    self.poisoned.store(true, Ordering::Relaxed);
                }
                if self
                    .busy
                    .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |v| v.checked_add(1))
                    .is_err()
                {
                    self.saturated.store(true, Ordering::Relaxed);
                }
                None
            }
        }
    }
    fn begin(
        &self,
        settings: &SharedSettingsSnapshot,
        value: TypedObservation,
        queue_us: u64,
    ) -> Option<Span<'_>> {
        let probe = actual_owner::probe();
        let at = clock_point();
        self.with(|s| s.begin(settings, value, probe, queue_us, at))?
            .map(|serial| Span {
                recorder: self,
                serial,
            })
    }
}
pub(crate) struct Span<'a> {
    recorder: &'a Recorder,
    serial: u64,
}
impl Drop for Span<'_> {
    fn drop(&mut self) {
        let _ = self.recorder.with(|s| s.interrupt(self.serial));
    }
}
pub(crate) fn begin(
    settings: &SharedSettingsSnapshot,
    value: TypedObservation,
    queue_us: u64,
) -> Option<Span<'static>> {
    super::all_owner::ordinary_begin(settings, value, queue_us);
    CONTEXT.get()?.begin(settings, value, queue_us)
}
pub(crate) fn mark(span: &Option<Span<'_>>, phase: Phase) {
    if let Some(span) = span {
        let at = clock_point();
        let _ = span.recorder.with(|s| s.mark(span.serial, phase, at));
    }
}
pub(crate) fn end(span: &Option<Span<'_>>, wall_us: u64) {
    super::all_owner::ordinary_end(wall_us);
    if let Some(span) = span {
        let at = clock_point();
        let _ = span.recorder.with(|s| s.end(span.serial, wall_us, at));
    }
}
pub(crate) fn complete(clock: &Option<ProcessingClock>) {
    super::all_owner::ordinary_complete(clock);
    if let Some(recorder) = CONTEXT.get() {
        let probe = actual_owner::probe();
        let fence = clock.as_ref().and_then(|c| c.current_fence().ok());
        let _ = recorder.with(|s| s.complete(probe, fence));
    }
}
pub(crate) fn snapshot() -> Option<View> {
    let r = CONTEXT.get()?;
    let data = r.with(|s| s.data);
    Some(View {
        data,
        busy: r.busy.load(Ordering::Relaxed),
        poisoned: r.poisoned.load(Ordering::Relaxed),
        saturated: r.saturated.load(Ordering::Relaxed),
    })
}
#[cfg(test)]
#[path = "body_owner/spec.rs"]
mod spec;
