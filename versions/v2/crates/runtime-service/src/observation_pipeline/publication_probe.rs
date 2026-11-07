//! Instance-local TEST-ONLY fixture evidence; never runtime authority.
use super::{ObservationPipeline, completion::FailureRead, status::ObservationCacheRead};
use std::fmt::{self, Write};
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicU8, AtomicU64, Ordering},
};
use v2_market_observation::{
    ObservationFamily, ObservationSnapshot, continuation::ProcessingFence,
};
use v2_runtime_core::SharedSettingsSnapshot;

pub(crate) enum SnapshotRead {
    Delayed,
    Empty,
    Snapshot(Arc<ObservationSnapshot>),
}

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Statistics {
    pub epoch: Option<u64>,
    pub attempts: u64,
    pub publications: u64,
    pub ordinary_units: u64,
    pub last_fence: Option<ProcessingFence>,
    pub mixed: bool,
    pub saturated: bool,
}

#[derive(Debug, Default)]
pub(crate) struct ReadTrace {
    counts: [u64; 4],
    last_observed: Option<u64>,
    saturated: bool,
}
impl ReadTrace {
    pub(crate) fn record(&mut self, read: &SnapshotRead) {
        self.last_observed = match read {
            SnapshotRead::Snapshot(s) => s
                .families
                .iter()
                .find(|f| f.family == ObservationFamily::ExecutedTrade)
                .map(|f| f.observed),
            _ => None,
        };
        let i = match read {
            SnapshotRead::Delayed => 0,
            SnapshotRead::Empty => 1,
            SnapshotRead::Snapshot(_) if self.last_observed.is_none() => 2,
            SnapshotRead::Snapshot(_) => 3,
        };
        increment(&mut self.counts[i], &mut self.saturated);
    }
}

fn increment(value: &mut u64, saturated: &mut bool) {
    match value.checked_add(1) {
        Some(n) => *value = n,
        None => *saturated = true,
    }
}

pub(in crate::observation_pipeline) struct PublicationProbe {
    parent_oracle: super::continuation_export::native_support::CaptureOracle,
    settings: SharedSettingsSnapshot,
    data: Mutex<Statistics>,
    faults: AtomicU8,
    attempt_progress: AtomicU64,
    export_route: Mutex<Option<std::sync::Weak<super::continuation_export::Control>>>,
}

impl PublicationProbe {
    pub(in crate::observation_pipeline) fn new(settings: SharedSettingsSnapshot) -> Self {
        Self {
            parent_oracle: super::continuation_export::native_support::CaptureOracle::new(),
            settings,
            data: Mutex::new(Statistics::default()),
            faults: AtomicU8::new(0),
            attempt_progress: AtomicU64::new(0),
            export_route: Mutex::new(None),
        }
    }
    pub(in crate::observation_pipeline) fn statistics(&self) -> Option<Statistics> {
        self.lock().map(|s| *s)
    }
    pub(in crate::observation_pipeline) fn enable_parent_oracle(&self) {
        self.parent_oracle.enable();
    }
    pub(in crate::observation_pipeline) fn note_parent_header(
        &self,
        h: &super::owner::continuation::ParentCaptureHeader,
    ) {
        self.parent_oracle.record(h, &self.settings);
    }
    pub(in crate::observation_pipeline) fn take_parent_header(
        &self,
    ) -> Result<Option<Box<super::owner::continuation::ParentCaptureHeader>>, &'static str> {
        self.parent_oracle.take()
    }
    pub(in crate::observation_pipeline) fn attach_export_route(
        &self,
        route: &Arc<super::continuation_export::Control>,
    ) {
        if !Arc::ptr_eq(&self.settings, route.settings()) {
            return;
        }
        if let Ok(mut slot) = self.export_route.try_lock() {
            *slot = Some(Arc::downgrade(route));
        }
    }
    pub(in crate::observation_pipeline) fn export_route_for_test(
        &self,
    ) -> Option<Arc<super::continuation_export::Control>> {
        self.export_route.try_lock().ok()?.as_ref()?.upgrade()
    }
    fn lock(&self) -> Option<std::sync::MutexGuard<'_, Statistics>> {
        match self.data.try_lock() {
            Ok(s) => Some(s),
            Err(e) => {
                // Sticky: bit1=busy/missed, bit2=poisoned; never recover exactness.
                self.faults.fetch_or(
                    if matches!(e, std::sync::TryLockError::Poisoned(_)) {
                        2
                    } else {
                        1
                    },
                    Ordering::Relaxed,
                );
                None
            }
        }
    }
    fn update(&self, epoch: u64, valid: bool, update: impl FnOnce(&mut Statistics)) {
        let Some(mut s) = self.lock() else {
            return;
        };
        if !valid || s.epoch.is_some_and(|e| e != epoch) {
            s.mixed = true;
        }
        if s.mixed {
            return;
        }
        s.epoch = Some(epoch);
        update(&mut s);
    }
    pub(in crate::observation_pipeline) fn attempt(
        &self,
        epoch: u64,
        snapshot: &ObservationSnapshot,
    ) {
        let valid = snapshot.settings_revision == self.settings.revision()
            && snapshot.settings_fingerprint == self.settings.fingerprint();
        self.update(epoch, valid, |s| {
            increment(&mut s.attempts, &mut s.saturated);
            // Observer-only mirror: readers cannot contend with a one-shot note.
            self.attempt_progress.store(s.attempts, Ordering::Release);
        });
    }
    pub(in crate::observation_pipeline) fn published(&self, epoch: u64) {
        self.update(epoch, true, |s| {
            increment(&mut s.publications, &mut s.saturated)
        });
    }
    pub(in crate::observation_pipeline) fn ordinary(
        &self,
        epoch: u64,
        settings: &SharedSettingsSnapshot,
        fence: Option<ProcessingFence>,
    ) {
        self.update(epoch, Arc::ptr_eq(settings, &self.settings), |s| {
            increment(&mut s.ordinary_units, &mut s.saturated);
            s.last_fence = fence;
        });
    }
}

/// A hard formatted-byte bound, including Debug escaping and its truncation label.
struct BoundedText {
    text: String,
    truncated: bool,
}
impl Write for BoundedText {
    fn write_str(&mut self, value: &str) -> fmt::Result {
        let mut n = value.len().min(16_384 - self.text.len());
        while !value.is_char_boundary(n) {
            n -= 1;
        }
        self.text.push_str(&value[..n]);
        self.truncated |= n != value.len();
        Ok(())
    }
}
fn bounded(arguments: fmt::Arguments<'_>) -> String {
    let mut out = BoundedText {
        text: String::with_capacity(16_384),
        truncated: false,
    };
    let _ = out.write_fmt(arguments);
    if out.truncated {
        const LABEL: &str = "...[TRUNCATED]";
        let mut n = out.text.len().min(16_384 - LABEL.len());
        while !out.text.is_char_boundary(n) {
            n -= 1;
        }
        out.text.truncate(n);
        out.text.push_str(LABEL);
    }
    out.text
}

enum PlanEvidence {
    Delayed,
    Empty,
    Pending,
    Active {
        closed: bool,
        finished: bool,
        failures: Box<[FailureRead; 3]>,
    },
}

impl fmt::Debug for PlanEvidence {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Delayed => f.write_str("Delayed"),
            Self::Empty => f.write_str("Empty"),
            Self::Pending => f.write_str("Pending"),
            Self::Active {
                closed,
                finished,
                failures,
            } => f
                .debug_struct("Active")
                .field("closed", closed)
                .field("finished", finished)
                .field("owner_child_receipt_failures", failures)
                .finish(),
        }
    }
}

impl ObservationPipeline {
    pub(crate) fn enable_publication_probe_for_test(
        &mut self,
        settings: SharedSettingsSnapshot,
    ) -> bool {
        let cold = Arc::strong_count(&self.active) == 1
            && self.active.try_read().is_ok_and(|p| p.is_none());
        cold && self.cache.attach_probe(settings).is_some()
    }
    pub(crate) fn snapshot_read_for_test(&self) -> SnapshotRead {
        match self.cache.try_read() {
            ObservationCacheRead::Delayed => SnapshotRead::Delayed,
            ObservationCacheRead::Ready(None) => SnapshotRead::Empty,
            ObservationCacheRead::Ready(Some(s)) => SnapshotRead::Snapshot(s),
        }
    }
    pub(crate) fn publication_evidence_for_test(&self, reads: &ReadTrace) -> String {
        let begin_us = super::mapper::monotonic_now_us();
        let probe = self.cache.probe_for_test();
        let plan = match self.active.try_read() {
            Err(_) => PlanEvidence::Delayed,
            Ok(p) => match p.as_ref() {
                None => PlanEvidence::Empty,
                Some(p) => {
                    if let Some(probe) = probe.as_ref()
                        && !Arc::ptr_eq(&probe.settings, &p.settings)
                    {
                        probe.update(0, false, |_| {});
                    }
                    match p.active.as_ref() {
                        None => PlanEvidence::Pending,
                        Some(a) => PlanEvidence::Active {
                            closed: a.ingress.is_closed(),
                            finished: a.completion.finished(),
                            failures: Box::new([
                                a.completion.failure().read(),
                                a.child.receipt().failure().read(),
                                a.actor.receipt().failure().read(),
                            ]),
                        },
                    }
                }
            },
        };
        let statistics = probe.as_ref().and_then(|p| p.statistics());
        let faults = probe.as_ref().map(|p| p.faults.load(Ordering::Relaxed));
        let end_us = super::mapper::monotonic_now_us();
        bounded(format_args!(
            "non_atomic_read_us=[{begin_us},{end_us}];reads={reads:?};plan={plan:?};probe={statistics:?};fault_bits={faults:?};not_market_acceptance=true"
        ))
    }
}

#[path = "publication_probe_spec.rs"]
mod spec;
