//! Fixed test-only transport phase capture; never a production telemetry path.
use std::{
    sync::{
        Mutex,
        atomic::{AtomicU64, Ordering},
    },
    thread::{JoinHandle, Result as ThreadResult},
    time::Instant,
};

#[derive(Clone, Copy)]
#[repr(usize)]
pub(crate) enum Phase {
    Enter,
    TcpConnected,
    SocketRegistered,
    WatchdogSpawned,
    HandshakeEnter,
    WatchdogAbortEnter,
    WatchdogAbortExit,
    HandshakeExit,
    WatchdogJoined,
    RegistryCleared,
}
const LABELS: [&str; 10] = [
    "enter",
    "tcp_connected",
    "socket_registered",
    "watchdog_spawned",
    "handshake_enter",
    "watchdog_abort_enter",
    "watchdog_abort_exit",
    "handshake_exit",
    "watchdog_joined",
    "registry_cleared",
];

#[derive(Debug)]
pub(crate) struct PhaseProbe {
    origin: Instant,
    stamps_us: Mutex<[Option<u64>; 10]>,
    lost: AtomicU64,
    duplicates: AtomicU64,
}
impl PhaseProbe {
    pub(crate) fn new(origin: Instant) -> Self {
        Self {
            origin,
            stamps_us: Mutex::new([None; 10]),
            lost: AtomicU64::new(0),
            duplicates: AtomicU64::new(0),
        }
    }
    pub(crate) fn mark(&self, phase: Phase) {
        let Ok(mut stamps) = self.stamps_us.try_lock() else {
            self.lost.fetch_add(1, Ordering::Relaxed);
            return;
        };
        let Ok(elapsed_us) = u64::try_from(self.origin.elapsed().as_micros()) else {
            self.lost.fetch_add(1, Ordering::Relaxed);
            return;
        };
        let stamp = &mut stamps[phase as usize];
        if stamp.is_some() {
            self.duplicates.fetch_add(1, Ordering::Relaxed);
        } else {
            *stamp = Some(elapsed_us);
        }
    }
    pub(crate) fn report(&self) -> PhaseReport {
        PhaseReport {
            stamps_us: *self.stamps_us.lock().expect("phase capture mutex"),
            lost: self.lost.load(Ordering::Relaxed),
            duplicates: self.duplicates.load(Ordering::Relaxed),
        }
    }
}

pub(crate) struct PhaseReport {
    stamps_us: [Option<u64>; 10],
    pub(crate) lost: u64,
    pub(crate) duplicates: u64,
}
impl PhaseReport {
    pub(crate) fn labeled_us(&self) -> [(&'static str, Option<u64>); 10] {
        std::array::from_fn(|index| (LABELS[index], self.stamps_us[index]))
    }
    pub(crate) fn complete(&self) -> bool {
        let core = [0, 1, 2, 3, 4, 7, 8, 9].map(|index| self.stamps_us[index]);
        if self.lost > 0
            || self.duplicates > 0
            || core.iter().any(Option::is_none)
            || core.windows(2).any(|pair| pair[0] > pair[1])
        {
            return false;
        }
        match (self.stamps_us[5], self.stamps_us[6]) {
            (None, None) => true,
            (Some(enter), Some(exit)) => {
                enter <= exit && Some(enter) >= core[2] && Some(exit) <= core[6]
            }
            _ => false,
        }
    }
}

/// The fixture server stays owned even when a transport assertion unwinds.
pub(crate) struct OwnedServer(Option<JoinHandle<()>>);
impl OwnedServer {
    pub(crate) fn new(handle: JoinHandle<()>) -> Self {
        Self(Some(handle))
    }
    pub(crate) fn join(mut self) -> ThreadResult<()> {
        self.0.take().expect("owned server handle").join()
    }
}
impl Drop for OwnedServer {
    fn drop(&mut self) {
        if let Some(handle) = self.0.take() {
            let _ = handle.join();
        }
    }
}

#[test]
fn captures_are_per_instance_without_fabricating_missing_phases() {
    let origin = Instant::now();
    let left = PhaseProbe::new(origin);
    let right = PhaseProbe::new(origin);
    left.mark(Phase::Enter);
    assert!(left.report().stamps_us[0].is_some());
    assert!(right.report().stamps_us.iter().all(Option::is_none));
    assert!(!left.report().complete());
    assert!(!right.report().complete());
}

#[test]
fn duplicate_and_contended_marks_invalidate_without_overwriting_or_waiting() {
    let probe = PhaseProbe::new(Instant::now());
    probe.mark(Phase::Enter);
    let original = probe.report().stamps_us[0];
    probe.mark(Phase::Enter);
    let held = probe.stamps_us.lock().unwrap();
    probe.mark(Phase::TcpConnected);
    drop(held);
    let report = probe.report();
    assert_eq!(report.stamps_us[0], original);
    assert_eq!(report.stamps_us[1], None);
    assert_eq!(report.lost, 1);
    assert_eq!(report.duplicates, 1);
    assert!(!report.complete());
}

#[test]
fn completeness_allows_early_watchdog_abort_and_honest_disarming() {
    let mut report = PhaseReport {
        stamps_us: [
            Some(0),
            Some(1),
            Some(2),
            Some(5),
            Some(6),
            Some(3),
            Some(4),
            Some(7),
            Some(8),
            Some(9),
        ],
        lost: 0,
        duplicates: 0,
    };
    assert!(report.complete(), "watchdog can run before caller resumes");
    report.stamps_us[5] = None;
    assert!(!report.complete(), "one absent abort stamp is incomplete");
    report.stamps_us[6] = None;
    assert!(
        report.complete(),
        "disarmed watchdog does not invent aborts"
    );
    report.stamps_us[4] = Some(99);
    assert!(!report.complete(), "handshake clocks must remain ordered");
}
