//! Independent point controls. Gap revisions are not fence transaction revisions.
use super::currency_fence::{CurrencyFence, FenceWrite};
use std::sync::{
    Arc, Weak,
    atomic::{AtomicBool, AtomicU64, Ordering},
};
use v2_market_observation::ObservationFamily;
use v2_runtime_core::SharedSettingsSnapshot;
mod gaps;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum PointRole {
    Mark,
    Oi,
}
impl PointRole {
    pub(in crate::observation_pipeline) fn for_family(family: ObservationFamily) -> Option<Self> {
        match family {
            ObservationFamily::ReferencePrice => Some(Self::Mark),
            ObservationFamily::CurrentOpenInterest => Some(Self::Oi),
            _ => None,
        }
    }
    fn index(self) -> usize {
        match self {
            Self::Mark => 0,
            Self::Oi => 1,
        }
    }
}

#[derive(Default)]
struct PointControl {
    fence: CurrencyFence,
    known_epoch: AtomicU64,
    admitted_epoch: AtomicU64,
    gap_revision: AtomicU64,
    gaps: gaps::EpochGaps,
    exhausted: AtomicBool,
}

pub(crate) struct PointCurrency {
    settings: SharedSettingsSnapshot,
    rows: [PointControl; 2],
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct PointControlRead {
    pub known_epoch: u64,
    pub admitted_epoch: u64,
    pub gap_revision: u64,
    pub scope_gap_revision: Option<u64>,
    pub gap_receive_time_us: u64,
    pub unclocked_gap_detection_us: u64,
    pub exhausted: bool,
}

#[derive(Clone, Debug)]
pub(crate) struct PointCurrencyRead {
    pub(crate) market_epoch: Option<u64>,
    pub scope: Weak<PointCurrency>,
    rows: [Option<PointControlRead>; 2],
}
impl PartialEq for PointCurrencyRead {
    fn eq(&self, other: &Self) -> bool {
        Weak::ptr_eq(&self.scope, &other.scope)
            && self.rows == other.rows
            && self.market_epoch == other.market_epoch
    }
}
impl Eq for PointCurrencyRead {}
impl PointCurrencyRead {
    pub(super) fn invalidate(&mut self, role: PointRole) {
        self.rows[role.index()] = None;
    }
    pub fn role(&self, role: PointRole) -> Option<PointControlRead> {
        self.rows[role.index()]
    }
}

/// Keeps each typed mutation and the enclosing send inside its coherence interval.
pub(in crate::observation_pipeline) struct PointWrite<'a> {
    row: &'a PointControl,
    _fence: FenceWrite<'a>,
}

impl PointCurrency {
    pub fn new(settings: SharedSettingsSnapshot) -> Self {
        Self {
            settings,
            rows: std::array::from_fn(|_| PointControl::default()),
        }
    }
    pub fn settings(&self) -> &SharedSettingsSnapshot {
        &self.settings
    }
    pub(in crate::observation_pipeline) fn begin(&self, role: PointRole) -> PointWrite<'_> {
        let row = &self.rows[role.index()];
        PointWrite {
            row,
            _fence: row.fence.begin(),
        }
    }
    /// One atomic gap stamp, captured once by the validated binding factory.
    #[cfg(test)]
    pub fn capture_gap(&self, role: PointRole) -> Option<u64> {
        let row = &self.rows[role.index()];
        let gap = row.gap_revision.load(Ordering::SeqCst);
        (!row.exhausted.load(Ordering::SeqCst)).then_some(gap)
    }
    /// A validated producer retires an older epoch without admitting any data.
    /// Slot contention returns immediately; old leases cannot mutate a new epoch.
    pub fn capture_scoped_gap(&self, role: PointRole, epoch: u64) -> Option<(u64, u64)> {
        if epoch == 0 {
            return None;
        }
        let write = self.begin(role);
        write.observe_epoch(epoch);
        if epoch < self.known_epoch(role) || write.row.exhausted.load(Ordering::SeqCst) {
            return None;
        }
        let scope = write.row.gaps.prepare(epoch)?;
        Some((write.row.gap_revision.load(Ordering::SeqCst), scope.ordinal))
    }
    pub fn known_epoch(&self, role: PointRole) -> u64 {
        self.rows[role.index()].known_epoch.load(Ordering::SeqCst)
    }
    /// Both row copies and all consumer telemetry are inside BOTH read intervals.
    /// An unavailable role does not invalidate the other role's coherent result.
    pub fn snapshot_with<T>(scope: &Arc<Self>, read: impl FnOnce() -> T) -> (PointCurrencyRead, T) {
        let copy = |row: &PointControl| {
            let known_epoch = row.known_epoch.load(Ordering::SeqCst);
            let scoped = row.gaps.read(known_epoch);
            PointControlRead {
                known_epoch,
                admitted_epoch: row.admitted_epoch.load(Ordering::SeqCst),
                gap_revision: row.gap_revision.load(Ordering::SeqCst),
                scope_gap_revision: scoped.map(|value| value.ordinal),
                gap_receive_time_us: scoped.map_or(0, |value| value.receive_us),
                unclocked_gap_detection_us: scoped.map_or(0, |value| value.unclocked_detection_us),
                exhausted: row.exhausted.load(Ordering::SeqCst),
            }
        };
        let (mark_ok, (oi_ok, (mark, oi, value))) = scope.rows[0].fence.read_with(|| {
            scope.rows[1]
                .fence
                .read_with(|| (copy(&scope.rows[0]), copy(&scope.rows[1]), read()))
        });
        (
            PointCurrencyRead {
                market_epoch: Some(0),
                scope: Arc::downgrade(scope),
                rows: [mark_ok.then_some(mark), oi_ok.then_some(oi)],
            },
            value,
        )
    }
}

impl PointWrite<'_> {
    /// Validated producer/quality evidence may retire a prior epoch without data.
    pub fn observe_epoch(&self, epoch: u64) {
        self.row.known_epoch.fetch_max(epoch, Ordering::SeqCst);
    }
    /// Called only after the actual DATA enqueue succeeds, never for quality.
    pub fn commit_data(&self, epoch: u64) {
        self.row.admitted_epoch.fetch_max(epoch, Ordering::SeqCst);
    }
    /// Counts an actual gap; successful data must not increment this counter.
    #[cfg(test)]
    pub fn record_gap(&self) {
        self.record_gap_for_epoch(0, 0, crate::now_us(), 0);
    }
    pub fn record_gap_for_epoch(
        &self,
        epoch: u64,
        receive_us: u64,
        detected_us: u64,
        physical_floor: u64,
    ) {
        let current = || {
            self.row
                .known_epoch
                .load(Ordering::SeqCst)
                .max(physical_floor)
        };
        if epoch > 0 && epoch < current() {
            return;
        }
        let ordinal =
            match self
                .row
                .gap_revision
                .fetch_update(Ordering::SeqCst, Ordering::SeqCst, |v| v.checked_add(1))
            {
                Ok(old) => old + 1,
                Err(_) => {
                    self.row.exhausted.store(true, Ordering::SeqCst);
                    return;
                }
            };
        let known = current();
        if epoch > 0 && epoch < known {
            return;
        }
        if epoch > 0
            && epoch == known
            && self
                .row
                .gaps
                .observe(epoch, ordinal, receive_us, detected_us)
        {
            return;
        }
        // A relevant loss cannot disappear merely because a slot was busy.
        // Replacement by a newer epoch already makes an older loss historical.
        if epoch == 0 || epoch >= current() {
            self.row
                .gaps
                .observe_unknown(ordinal, receive_us, detected_us);
        }
    }
}

#[cfg(test)]
mod spec;
