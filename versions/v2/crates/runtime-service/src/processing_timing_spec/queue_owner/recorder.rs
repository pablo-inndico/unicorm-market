//! Bounded test-only capture; correlation runs cold after actual worker joins.
use super::{Event, Key, Mode, OwnerHistory, State, control};
use std::sync::{
    Arc, Mutex, OnceLock,
    atomic::{AtomicBool, AtomicU64, Ordering},
};
use v2_runtime_core::SharedSettingsSnapshot;
pub(super) struct Recorder {
    pub(super) settings: SharedSettingsSnapshot,
    pub(super) state: Mutex<Box<State>>,
    pub(super) history: Mutex<OwnerHistory>,
    pub(super) control: control::Control,
    pub(super) serial: AtomicU64,
    pub(super) busy: AtomicU64,
    pub(super) owner_dropped: AtomicU64,
    pub(super) bad_scope: AtomicU64,
    pub(super) age_count: AtomicU64,
    pub(super) age_max: AtomicU64,
    pub(super) poisoned: AtomicBool,
    pub(super) saturated: AtomicBool,
    pub(super) target: OnceLock<Key>,
    pub(super) capture_tx: std::sync::mpsc::SyncSender<Event>,
    pub(super) capture_rx: Mutex<std::sync::mpsc::Receiver<Event>>,
    pub(super) capture_lost: AtomicU64,
    pub(super) capture_disconnected: AtomicBool,
    pub(super) campaign: Option<Mutex<super::campaign::Campaign>>,
    pub(super) clock_mode: super::ClockMode,
}
impl Recorder {
    pub(super) fn new(settings: SharedSettingsSnapshot, mode: Mode) -> Self {
        let (capture_tx, capture_rx) = std::sync::mpsc::sync_channel(CAPTURE_CAPACITY);
        Self {
            state: Mutex::new(Box::new(State::new(settings.clone()))),
            settings,
            history: Mutex::new(OwnerHistory::default()),
            control: control::Control::new(mode),
            serial: AtomicU64::new(0),
            busy: AtomicU64::new(0),
            owner_dropped: AtomicU64::new(0),
            bad_scope: AtomicU64::new(0),
            age_count: AtomicU64::new(0),
            age_max: AtomicU64::new(0),
            poisoned: AtomicBool::new(false),
            saturated: AtomicBool::new(false),
            target: OnceLock::new(),
            capture_tx,
            capture_rx: Mutex::new(capture_rx),
            capture_lost: AtomicU64::new(0),
            capture_disconnected: AtomicBool::new(false),
            campaign: None,
            clock_mode: super::ClockMode::Full,
        }
    }
    pub(super) fn inc(&self, counter: &AtomicU64) {
        if counter
            .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |v| v.checked_add(1))
            .is_err()
        {
            self.saturated.store(true, Ordering::Relaxed);
        }
    }
    pub(super) fn with<T>(&self, op: impl FnOnce(&mut State) -> T) -> Option<T> {
        match self.state.try_lock() {
            Ok(mut s) => Some(op(&mut s)),
            Err(error) => {
                if matches!(error, std::sync::TryLockError::Poisoned(_)) {
                    self.poisoned.store(true, Ordering::Relaxed);
                }
                self.inc(&self.busy);
                None
            }
        }
    }
    pub(super) fn scope(&self, settings: &SharedSettingsSnapshot) -> bool {
        if Arc::ptr_eq(&self.settings, settings) {
            true
        } else {
            self.inc(&self.bad_scope);
            false
        }
    }
    pub(super) fn owner_snapshot(&self) -> OwnerHistory {
        match self.history.try_lock() {
            Ok(h) => *h,
            Err(_) => {
                self.inc(&self.owner_dropped);
                OwnerHistory::default()
            }
        }
    }
}

// Capture failures describe the observer, never actual ingress delivery.
#[derive(Debug, Eq, PartialEq)]
pub(super) enum CaptureError {
    Scope,
    Full,
    Disconnected,
}
pub(super) const CAPTURE_CAPACITY: usize = 512;
impl Recorder {
    pub(super) fn capture(
        &self,
        settings: &SharedSettingsSnapshot,
        event: Event,
    ) -> Result<(), CaptureError> {
        if !self.scope(settings) {
            return Err(CaptureError::Scope);
        }
        match self.capture_tx.try_send(event) {
            Ok(()) => Ok(()),
            Err(std::sync::mpsc::TrySendError::Full(_)) => {
                self.inc(&self.capture_lost);
                self.saturated.store(true, Ordering::Relaxed);
                Err(CaptureError::Full)
            }
            Err(std::sync::mpsc::TrySendError::Disconnected(_)) => {
                self.inc(&self.capture_lost);
                self.capture_disconnected.store(true, Ordering::Relaxed);
                Err(CaptureError::Disconnected)
            }
        }
    }
    /// Cold only: acquire both locks before consuming, then reduce each event once.
    pub(super) fn drain(&self) -> Option<usize> {
        if let Some(campaign) = &self.campaign {
            return super::campaign::drain(self, campaign);
        }
        self.with(|state| {
            let receiver = match self.capture_rx.try_lock() {
                Ok(receiver) => receiver,
                Err(error) => {
                    if matches!(error, std::sync::TryLockError::Poisoned(_)) {
                        self.poisoned.store(true, Ordering::Relaxed);
                    }
                    self.inc(&self.busy);
                    return None;
                }
            };
            let mut drained = 0;
            for _ in 0..CAPTURE_CAPACITY {
                let Ok(event) = receiver.try_recv() else {
                    break;
                };
                let _ = state.record(&self.settings, event);
                drained += 1;
            }
            Some(drained)
        })
        .flatten()
    }
}
#[cfg(test)]
mod capture_spec {
    use super::super::spec_fixture::{events, key, ordinary, settings};
    use super::*;

    #[test]
    fn producer_and_owner_capture_survive_held_state_then_join_once() {
        let s = settings();
        let r = Recorder::new(s.clone(), Mode::Off);
        let input = events(key(&s, 3), ordinary());
        let held = r.state.lock().unwrap();
        std::thread::scope(|scope| {
            let producer = scope.spawn(|| r.capture(&s, input[0]));
            let owner = scope.spawn(|| (r.capture(&s, input[1]), r.capture(&s, input[2])));
            assert_eq!(producer.join().unwrap(), Ok(()));
            assert_eq!(owner.join().unwrap(), (Ok(()), Ok(())));
        });
        drop(held);
        assert_eq!(r.drain(), Some(3));
        assert_eq!(r.with(|s| s.view().matched), Some(1));
        assert_eq!(r.drain(), Some(0), "cold snapshots must not replay events");
        assert_eq!(r.with(|s| s.view().events), Some(3));
        assert_eq!(r.busy.load(Ordering::Relaxed), 0);
        assert!(Arc::ptr_eq(&r.settings, &s));
    }
    #[test]
    fn capture_capacity_is_exact_and_full_never_reduces_or_overwrites() {
        let s = settings();
        let r = Recorder::new(s.clone(), Mode::Off);
        let Event::Send {
            key, mut attempt, ..
        } = events(key(&s, 3), ordinary())[0]
        else {
            unreachable!();
        };
        for i in 0..=CAPTURE_CAPACITY {
            attempt.serial = i as u64 + 1;
            attempt.span.before.stamp.at_us = 20 + i as u64 * 3;
            attempt.span.after.stamp.at_us = 21 + i as u64 * 3;
            let event = Event::Send {
                key,
                attempt,
                outcome: if i == CAPTURE_CAPACITY {
                    super::super::SendOutcome::Accepted
                } else {
                    super::super::SendOutcome::Full
                },
            };
            assert_eq!(
                r.capture(&s, event),
                if i < CAPTURE_CAPACITY {
                    Ok(())
                } else {
                    Err(CaptureError::Full)
                }
            );
        }
        assert!(r.saturated.load(Ordering::Relaxed));
        assert_eq!(r.with(|s| s.view().events), Some(0));
        assert_eq!(r.capture_lost.load(Ordering::Relaxed), 1);
        assert_eq!(r.drain(), Some(CAPTURE_CAPACITY));
        assert_eq!(r.drain(), Some(0));
        assert_eq!(r.with(|s| s.view().events), Some(CAPTURE_CAPACITY as u64));
        assert_eq!(
            r.with(|s| s.view().full_attempts),
            Some(Some(CAPTURE_CAPACITY as u64))
        );
        assert_eq!(r.with(|s| s.view().first_fault), Some(None));
        assert_eq!(
            r.with(|s| s.flows[0].unwrap().last_attempt.unwrap().serial),
            Some(CAPTURE_CAPACITY as u64)
        );
        assert_eq!(r.with(|s| s.flows[0].unwrap().accepted), Some(None));
    }
    #[test]
    fn disconnected_capture_is_explicit_and_never_changes_state() {
        let s = settings();
        let r = Recorder::new(s.clone(), Mode::Off);
        let (_replacement_tx, replacement_rx) = std::sync::mpsc::sync_channel(1);
        *r.capture_rx.lock().unwrap() = replacement_rx;
        assert_eq!(
            r.capture(&s, events(key(&s, 3), ordinary())[0]),
            Err(CaptureError::Disconnected)
        );
        assert!(r.capture_disconnected.load(Ordering::Relaxed));
        assert_eq!(r.capture_lost.load(Ordering::Relaxed), 1);
        assert_eq!(r.with(|s| s.view().events), Some(0));
    }
    #[test]
    fn foreign_equal_settings_are_rejected_before_buffering() {
        let s = settings();
        let other = settings();
        assert_eq!(s.fingerprint(), other.fingerprint());
        let r = Recorder::new(s.clone(), Mode::Off);
        assert_eq!(
            r.capture(&other, events(key(&s, 3), ordinary())[0]),
            Err(CaptureError::Scope)
        );
        assert_eq!(r.bad_scope.load(Ordering::Relaxed), 1);
        assert_eq!(r.drain(), Some(0));
        assert!(Arc::ptr_eq(&r.settings, &s));
    }
    #[test]
    fn cold_drain_does_not_consume_before_acquiring_state() {
        let s = settings();
        let r = Recorder::new(s.clone(), Mode::Off);
        for e in events(key(&s, 3), ordinary()) {
            assert_eq!(r.capture(&s, e), Ok(()));
        }
        let held = r.state.lock().unwrap();
        assert_eq!(r.drain(), None);
        drop(held);
        assert_eq!(r.drain(), Some(3));
        assert_eq!(r.with(|s| s.view().matched), Some(1));
    }
}
