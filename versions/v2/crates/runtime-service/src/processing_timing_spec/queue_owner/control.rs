//! Bounded synthetic stimuli ONLY; no trace/state lock is held while waiting.
use super::*;
use std::{
    sync::{
        OnceLock,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Mode {
    Off,
    ProducerHeld,
    ReceiverHeld,
    PopBeforeReturn,
}
#[derive(Clone, Copy, Debug)]
pub(crate) struct Queued {
    pub key: Key,
    pub after_actual_ok: Point,
}
#[derive(Clone, Copy, Debug)]
pub(crate) struct ControlView {
    pub mode: Mode,
    pub armed: bool,
    pub owner_parked: bool,
    pub timed_out: bool,
    pub queued: Option<Queued>,
    pub pause_before: Option<Point>,
    pub pause_after: Option<Point>,
}
pub(super) struct Control {
    mode: Mode,
    armed: AtomicBool,
    used: AtomicBool,
    parked: AtomicBool,
    ready: AtomicBool,
    aged: AtomicBool,
    cancelled: AtomicBool,
    timed_out: AtomicBool,
    queued: OnceLock<Queued>,
    before: OnceLock<Point>,
    after: OnceLock<Point>,
}
fn selected(key: Key) -> bool {
    matches!(
        key.identity,
        super::super::body_owner::Identity::Reported { request: 3, .. }
    )
}
impl Control {
    pub(super) fn new(mode: Mode) -> Self {
        Self {
            mode,
            armed: AtomicBool::new(false),
            used: AtomicBool::new(false),
            parked: AtomicBool::new(false),
            ready: AtomicBool::new(false),
            aged: AtomicBool::new(false),
            cancelled: AtomicBool::new(false),
            timed_out: AtomicBool::new(false),
            queued: OnceLock::new(),
            before: OnceLock::new(),
            after: OnceLock::new(),
        }
    }
    fn wait(&self, condition: impl Fn() -> bool) {
        let deadline = Instant::now() + Duration::from_secs(2);
        while !condition() && !self.cancelled.load(Ordering::Acquire) {
            if Instant::now() >= deadline {
                self.timed_out.store(true, Ordering::Release);
                break;
            }
            std::thread::sleep(Duration::from_micros(100));
        }
    }
    pub(super) fn arm(&self) {
        self.armed.store(true, Ordering::Release);
        if self.mode == Mode::ReceiverHeld {
            self.wait(|| self.parked.load(Ordering::Acquire));
        }
    }
    fn pause(&self) {
        let _ = self.before.set(clock_point());
        std::thread::sleep(Duration::from_micros(2000));
        let _ = self.after.set(clock_point());
    }
    pub(super) fn before_send(&self, key: Key) {
        if self.mode == Mode::ProducerHeld
            && selected(key)
            && self.armed.load(Ordering::Acquire)
            && !self.used.swap(true, Ordering::AcqRel)
        {
            self.pause();
        }
    }
    pub(super) fn before_pop(&self) {
        if self.mode == Mode::ReceiverHeld
            && self.armed.load(Ordering::Acquire)
            && !self.used.swap(true, Ordering::AcqRel)
        {
            self.parked.store(true, Ordering::Release);
            self.wait(|| self.ready.load(Ordering::Acquire));
            if !self.cancelled.load(Ordering::Acquire) {
                self.pause();
            }
        }
    }
    pub(super) fn before_return_point(&self, key: Key) {
        if self.mode == Mode::PopBeforeReturn
            && selected(key)
            && self.armed.load(Ordering::Acquire)
            && !self.used.swap(true, Ordering::AcqRel)
        {
            self.queued
                .set(Queued {
                    key,
                    after_actual_ok: clock_point(),
                })
                .ok();
            self.ready.store(true, Ordering::Release);
            self.wait(|| self.aged.load(Ordering::Acquire));
            if !self.cancelled.load(Ordering::Acquire) {
                self.pause();
            }
        }
    }
    pub(super) fn accepted(&self, key: Key, point: Point) {
        if selected(key) {
            self.queued
                .set(Queued {
                    key,
                    after_actual_ok: point,
                })
                .ok();
            self.ready.store(true, Ordering::Release);
        }
    }
    pub(super) fn age(&self, key: Key) {
        if selected(key) {
            self.aged.store(true, Ordering::Release);
        }
    }
    pub(super) fn cancel(&self) {
        self.cancelled.store(true, Ordering::Release);
    }
    pub(super) fn view(&self) -> ControlView {
        ControlView {
            mode: self.mode,
            armed: self.armed.load(Ordering::Acquire),
            owner_parked: self.parked.load(Ordering::Acquire),
            timed_out: self.timed_out.load(Ordering::Acquire),
            queued: self.queued.get().copied(),
            pause_before: self.before.get().copied(),
            pause_after: self.after.get().copied(),
        }
    }
}
#[cfg(test)]
mod recorder_spec {
    use super::super::spec_fixture::settings;
    use super::super::*;
    #[test]
    fn contended_recording_returns_unknown_without_waiting_or_replacing_settings() {
        let s = settings();
        let r = Recorder::new(s.clone(), Mode::Off);
        let _held = r.state.lock().unwrap();
        assert!(r.with(|_| ()).is_none());
        assert_eq!(r.busy.load(Ordering::Relaxed), 1);
        assert!(std::sync::Arc::ptr_eq(&r.settings, &s));
    }
    #[test]
    fn poisoned_trace_state_is_explicit_without_panicking_the_caller() {
        let r = Recorder::new(settings(), Mode::Off);
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _held = r.state.lock().unwrap();
            panic!("synthetic trace poison");
        }));
        assert!(r.with(|_| ()).is_none());
        assert!(r.poisoned.load(Ordering::Relaxed));
    }
}
