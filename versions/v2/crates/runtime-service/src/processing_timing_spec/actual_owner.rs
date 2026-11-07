//! Opt-in TEST-ONLY whole-unit evidence. No lock is held across owner work.
use std::sync::atomic::{AtomicU8, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use v2_market_observation::ObservationFamily;
use v2_market_observation::continuation::{ProcessingClock, ProcessingFence};
use v2_runtime_core::SharedSettingsSnapshot;
pub(crate) const BUSY: u8 = 1;
pub(crate) const POISONED: u8 = 2;
pub(crate) const MIXED: u8 = 4;
pub(crate) const MISSING_CLOCK: u8 = 8;
pub(crate) const SATURATED: u8 = 16;
#[path = "actual_owner/types.rs"]
mod types;
pub(crate) use types::*;
pub(crate) struct Recorder {
    settings: SharedSettingsSnapshot,
    enabled: bool,
    data: Mutex<Summary>,
    flags: AtomicU8,
    missed: AtomicU64,
    ended_unrecorded: AtomicU64,
}
static CONTEXT: OnceLock<Recorder> = OnceLock::new();
pub(crate) const STORAGE_BYTES: usize = std::mem::size_of::<OnceLock<Recorder>>();
pub(crate) use crate::observation_pipeline::mapper::monotonic_now_us as now;
/// Cold, single-install context. Configuration always retains the full Arc.
pub(crate) fn configure(settings: SharedSettingsSnapshot, enabled: bool) -> bool {
    CONTEXT.set(Recorder::new(settings, enabled)).is_ok()
}
fn current(clock: &Option<ProcessingClock>) -> Option<ProcessingFence> {
    clock.as_ref().and_then(|c| c.current_fence().ok())
}
pub(crate) fn begin(
    settings: &SharedSettingsSnapshot,
    clock: &Option<ProcessingClock>,
    unit: Unit,
    source: Option<(ObservationFamily, u64)>,
) -> Option<Span<'static>> {
    CONTEXT.get()?.begin(settings, current(clock), unit, source)
}
pub(crate) fn finish(span: Option<Span<'_>>, clock: &Option<ProcessingClock>) {
    if let Some(span) = span {
        span.finish(current(clock));
    }
}
pub(crate) fn probe() -> Probe {
    CONTEXT.get().map_or_else(
        || Probe {
            read_begin_us: now(),
            read_end_us: now(),
            ..Default::default()
        },
        Recorder::probe,
    )
}
pub(crate) fn snapshot() -> Option<Snapshot> {
    CONTEXT.get().map(Recorder::snapshot)
}
impl Recorder {
    fn new(settings: SharedSettingsSnapshot, enabled: bool) -> Self {
        Self {
            settings,
            enabled,
            data: Mutex::new(Summary::default()),
            flags: AtomicU8::new(0),
            missed: AtomicU64::new(0),
            ended_unrecorded: AtomicU64::new(0),
        }
    }
    fn flag(&self, bit: u8) {
        self.flags.fetch_or(bit, Ordering::Relaxed);
    }
    fn increment(&self, v: &mut u64) {
        match v.checked_add(1) {
            Some(n) => *v = n,
            None => self.flag(SATURATED),
        }
    }
    fn retire_unrecorded(&self, token: u64) {
        self.ended_unrecorded.store(token, Ordering::Release);
    }
    fn lock(&self) -> Option<MutexGuard<'_, Summary>> {
        match self.data.try_lock() {
            Ok(mut g) => {
                if g.current
                    .is_some_and(|p| p.token <= self.ended_unrecorded.load(Ordering::Acquire))
                {
                    g.current = None;
                }
                Some(g)
            }
            Err(e) => {
                self.flag(if matches!(e, std::sync::TryLockError::Poisoned(_)) {
                    POISONED
                } else {
                    BUSY
                });
                if self
                    .missed
                    .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |n| n.checked_add(1))
                    .is_err()
                {
                    self.flag(SATURATED);
                }
                None
            }
        }
    }
    fn begin(
        &self,
        settings: &SharedSettingsSnapshot,
        fence: Option<ProcessingFence>,
        unit: Unit,
        source: Option<(ObservationFamily, u64)>,
    ) -> Option<Span<'_>> {
        if !self.enabled {
            return None;
        }
        self.begin_at(settings, fence, unit, source, now(), cpu_now())
    }
    fn begin_at(
        &self,
        settings: &SharedSettingsSnapshot,
        fence: Option<ProcessingFence>,
        unit: Unit,
        source: Option<(ObservationFamily, u64)>,
        at: u64,
        cpu: Option<u64>,
    ) -> Option<Span<'_>> {
        if !self.enabled {
            return None;
        }
        if !Arc::ptr_eq(settings, &self.settings) {
            self.flag(MIXED);
            return None;
        }
        let Some(before) = fence else {
            self.flag(MISSING_CLOCK);
            return None;
        };
        let mut s = self.lock()?;
        if s.instance.is_some_and(|i| i != before.instance()) {
            self.flag(MIXED);
            return None;
        }
        if s.current.is_some() {
            self.flag(BUSY);
            return None;
        }
        let Some(token) = s.started.checked_add(1) else {
            self.flag(SATURATED);
            return None;
        };
        s.instance = Some(before.instance());
        s.started = token;
        let progress = Progress {
            token,
            unit,
            source,
            before_ordinal: before.ordinal(),
            begin_us: at,
            gap_us: s
                .last
                .filter(|v| {
                    (v.completed_ordinal, v.progress.token) == (Some(before.ordinal()), token - 1)
                })
                .and_then(|v| at.checked_sub(v.end_us)),
        };
        s.current = Some(progress);
        drop(s);
        Some(Span {
            recorder: self,
            progress,
            before,
            cpu,
            armed: true,
        })
    }
    fn probe(&self) -> Probe {
        let read_begin_us = now();
        let data = self.enabled.then(|| self.lock()).flatten();
        let flags = self.flags.load(Ordering::Relaxed);
        let value = Probe {
            instance: data.as_ref().and_then(|s| s.instance),
            read_begin_us,
            read_end_us: 0,
            flags,
            available: data.as_ref().is_some_and(|s| s.instance.is_some())
                && flags & (POISONED | MIXED | MISSING_CLOCK) == 0,
            current: data.as_ref().and_then(|s| s.current),
            last: data.as_ref().and_then(|s| s.last),
        };
        drop(data);
        Probe {
            read_end_us: now(),
            ..value
        }
    }
    fn snapshot(&self) -> Snapshot {
        let summary = self.enabled.then(|| self.lock().map(|s| *s)).flatten();
        let flags = self.flags.load(Ordering::Relaxed);
        Snapshot {
            available: summary.is_some_and(|s| s.instance.is_some())
                && flags & (POISONED | MIXED | MISSING_CLOCK) == 0,
            settings_identity: (self.settings.revision(), self.settings.fingerprint()),
            flags,
            missed_diagnostics: self.missed.load(Ordering::Relaxed),
            summary,
        }
    }
}
/// Dropped interrupted spans only update diagnostics, never a production clock.
pub(crate) struct Span<'a> {
    recorder: &'a Recorder,
    progress: Progress,
    before: ProcessingFence,
    cpu: Option<u64>,
    armed: bool,
}
impl Span<'_> {
    pub(crate) fn finish(self, after: Option<ProcessingFence>) {
        self.finish_at(after, now(), cpu_now());
    }
    fn finish_at(mut self, after: Option<ProcessingFence>, at: u64, cpu: Option<u64>) {
        self.armed = false;
        let Some(mut s) = self.recorder.lock() else {
            self.recorder.retire_unrecorded(self.progress.token);
            return;
        };
        if s.current.is_none_or(|p| p.token != self.progress.token) {
            self.recorder.flag(MIXED);
            return;
        }
        if after.is_some_and(|f| {
            f.instance() != self.before.instance()
                || self.before.ordinal().checked_add(1) != Some(f.ordinal())
        }) {
            self.recorder.flag(MIXED);
            s.current = None;
            return;
        }
        if after.is_none() {
            self.recorder.flag(MISSING_CLOCK);
        }
        let sample = Sample {
            progress: self.progress,
            completed_ordinal: after.map(|f| f.ordinal()),
            end_us: at,
            wall_us: at.saturating_sub(self.progress.begin_us),
            cpu_us: self.cpu.zip(cpu).and_then(|(a, b)| b.checked_sub(a)),
        };
        let i = self.progress.unit as usize;
        self.recorder.increment(&mut s.completed[i]);
        if s.worst_wall[i].is_none_or(|v| v.wall_us < sample.wall_us) {
            s.worst_wall[i] = Some(sample);
        }
        if sample.cpu_us.is_some() && s.worst_cpu[i].is_none_or(|v| v.cpu_us < sample.cpu_us) {
            s.worst_cpu[i] = Some(sample);
        }
        s.last = Some(sample);
        s.current = None;
    }
}
impl Drop for Span<'_> {
    fn drop(&mut self) {
        if self.armed {
            let Some(mut s) = self.recorder.lock() else {
                self.recorder.retire_unrecorded(self.progress.token);
                return;
            };
            if s.current.is_some_and(|p| p.token == self.progress.token) {
                self.recorder.increment(&mut s.interrupted);
                s.current = None;
            }
        }
    }
}
#[cfg(unix)]
/// Checked same-thread native CPU time in canonical microseconds, also for paired tests.
pub(crate) fn cpu_now() -> Option<u64> {
    let mut v = std::mem::MaybeUninit::<libc::timespec>::uninit();
    // SAFETY: valid output storage; check native success before initialization.
    if unsafe { libc::clock_gettime(libc::CLOCK_THREAD_CPUTIME_ID, v.as_mut_ptr()) } != 0 {
        return None;
    }
    // SAFETY: successful clock_gettime initialized this timespec.
    let v = unsafe { v.assume_init() };
    let seconds = u64::try_from(v.tv_sec).ok()?;
    let nanos = u64::try_from(v.tv_nsec).ok()?;
    if nanos >= 1_000_000_000 {
        return None;
    }
    u64::try_from(std::time::Duration::new(seconds, nanos.try_into().ok()?).as_micros()).ok()
}
#[cfg(not(unix))]
fn cpu_now() -> Option<u64> {
    None
}
#[path = "actual_owner_spec.rs"]
mod spec;
