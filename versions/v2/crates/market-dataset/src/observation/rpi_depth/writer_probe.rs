//! Dev-only fixed writer measurements; no production telemetry or persistence policy.
use std::{
    path::{Path, PathBuf},
    sync::{
        Arc, OnceLock,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::Instant,
};
use v2_runtime_core::SharedSettingsSnapshot;
mod types;
pub use types::{RpiDepthWriterSnapshot, RpiDepthWriterStage, RpiDepthWriterStageSnapshot};
#[cfg(test)]
mod spec;

struct Row {
    started: AtomicU64,
    succeeded: AtomicU64,
    failed: AtomicU64,
    total_us: AtomicU64,
    max_us: AtomicU64,
}
impl Row {
    fn new() -> Self {
        Self {
            started: AtomicU64::new(0),
            succeeded: AtomicU64::new(0),
            failed: AtomicU64::new(0),
            total_us: AtomicU64::new(0),
            max_us: AtomicU64::new(0),
        }
    }
    fn snapshot(&self) -> RpiDepthWriterStageSnapshot {
        let started = self.started.load(Ordering::Acquire);
        let succeeded = self.succeeded.load(Ordering::Acquire);
        let failed = self.failed.load(Ordering::Acquire);
        let done = succeeded.checked_add(failed);
        RpiDepthWriterStageSnapshot {
            started,
            succeeded,
            failed,
            inflight: done.and_then(|v| started.checked_sub(v)),
            total_us: self.total_us.load(Ordering::Acquire),
            max_us: done
                .filter(|n| *n > 0)
                .map(|_| self.max_us.load(Ordering::Acquire)),
        }
    }
}
static CURRENT: OnceLock<Arc<RpiDepthWriterProbe>> = OnceLock::new();

/// Process-scoped test-support observer, pinned to the full Settings allocation.
pub struct RpiDepthWriterProbe {
    root: PathBuf,
    settings: SharedSettingsSnapshot,
    epoch: Instant,
    attached: AtomicU64,
    invalid: AtomicBool,
    rows: [Row; 13],
}
impl RpiDepthWriterProbe {
    /// Explicit static-registry charge; the probe/root heap is allocator-observed.
    pub const STATIC_BYTES: usize = std::mem::size_of::<OnceLock<Arc<Self>>>();

    fn new(root: PathBuf, settings: SharedSettingsSnapshot) -> Self {
        Self {
            root,
            settings,
            epoch: Instant::now(),
            attached: AtomicU64::new(0),
            invalid: AtomicBool::new(false),
            rows: std::array::from_fn(|_| Row::new()),
        }
    }
    /// Cold install once before workers. It opens no capture and changes no Settings.
    pub fn install(root: PathBuf, settings: SharedSettingsSnapshot) -> Result<Arc<Self>, String> {
        if !root.is_absolute()
            || !root.is_dir()
            || root.is_symlink()
            || root
                .components()
                .any(|v| matches!(v, std::path::Component::ParentDir))
        {
            return Err("writer probe requires an existing absolute owned root".into());
        }
        let probe = Arc::new(Self::new(root, settings));
        CURRENT
            .set(probe.clone())
            .map_err(|_| "writer probe already installed")?;
        Ok(probe)
    }
    /// Existing cold-installed observer; no allocation, lock or state reset.
    pub fn current() -> Option<&'static Self> {
        CURRENT.get().map(Arc::as_ref)
    }
    /// The complete immutable internal authority, never a reduced configuration.
    pub fn settings_snapshot(&self) -> &SharedSettingsSnapshot {
        &self.settings
    }
    /// Requested observer/root/Arc bytes; the shared Settings is charged separately.
    pub fn requested_allocation_bytes(&self) -> usize {
        std::mem::size_of::<Self>() + 2 * std::mem::size_of::<usize>() + self.root.capacity()
    }
    fn matches(&self, family: &Path, settings: &SharedSettingsSnapshot) -> bool {
        family.starts_with(&self.root) && Arc::ptr_eq(settings, &self.settings)
    }
    fn add(&self, value: &AtomicU64, amount: u64) {
        if value
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |v| {
                v.checked_add(amount)
            })
            .is_err()
        {
            self.invalid.store(true, Ordering::Release);
        }
    }
    pub(super) fn span(&self, stage: RpiDepthWriterStage) -> Span<'_> {
        let start = Instant::now();
        self.add(&self.rows[stage as usize].started, 1);
        Span {
            probe: self,
            stage,
            start,
            succeeded: false,
        }
    }
    /// Fixed scalar read. Concurrent stage updates are explicitly provisional.
    pub fn snapshot(&self) -> RpiDepthWriterSnapshot {
        RpiDepthWriterSnapshot {
            schema_version: 1,
            provisional: true,
            elapsed_us_since_install: self.elapsed(self.epoch),
            attached_workers: self.attached.load(Ordering::Acquire),
            invalid: self.invalid.load(Ordering::Acquire),
            stages: std::array::from_fn(|i| self.rows[i].snapshot()),
        }
    }
    fn elapsed(&self, start: Instant) -> u64 {
        u64::try_from(start.elapsed().as_micros()).unwrap_or_else(|_| {
            self.invalid.store(true, Ordering::Release);
            u64::MAX
        })
    }
}

pub(super) fn select(
    family: &Path,
    settings: &SharedSettingsSnapshot,
) -> Option<Arc<RpiDepthWriterProbe>> {
    let probe = CURRENT.get().filter(|p| p.matches(family, settings))?;
    probe.add(&probe.attached, 1);
    Some(probe.clone())
}
pub(super) fn span(
    probe: Option<&RpiDepthWriterProbe>,
    stage: RpiDepthWriterStage,
) -> Option<Span<'_>> {
    probe.map(|p| p.span(stage))
}
pub(super) struct Span<'a> {
    probe: &'a RpiDepthWriterProbe,
    stage: RpiDepthWriterStage,
    start: Instant,
    succeeded: bool,
}
impl Span<'_> {
    pub(super) fn succeed(mut self) {
        self.succeeded = true;
    }
}
impl Drop for Span<'_> {
    fn drop(&mut self) {
        let row = &self.probe.rows[self.stage as usize];
        let elapsed = self.probe.elapsed(self.start);
        self.probe.add(&row.total_us, elapsed);
        row.max_us.fetch_max(elapsed, Ordering::AcqRel);
        self.probe.add(
            if self.succeeded {
                &row.succeeded
            } else {
                &row.failed
            },
            1,
        );
    }
}
