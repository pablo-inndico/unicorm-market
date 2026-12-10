//! Fixed epoch slots isolate historical gaps without blocking or allocating.
use std::sync::atomic::{AtomicU64, Ordering};
const REPLACING: u64 = 1 << 63;
const SLOTS: usize = 8;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(super) struct GapRead {
    pub ordinal: u64,
    pub receive_us: u64,
    pub unclocked_detection_us: u64,
}
#[derive(Default)]
struct Boundary {
    ordinal: AtomicU64,
    receive_us: AtomicU64,
    unclocked_detection_us: AtomicU64,
}
impl Boundary {
    fn observe(&self, ordinal: u64, receive: u64, detected: u64) {
        self.ordinal.fetch_max(ordinal, Ordering::SeqCst);
        if receive > 0 && receive <= detected {
            self.receive_us.fetch_max(receive, Ordering::SeqCst);
        } else {
            self.unclocked_detection_us
                .fetch_max(detected, Ordering::SeqCst);
        }
    }
    fn read(&self) -> GapRead {
        GapRead {
            ordinal: self.ordinal.load(Ordering::SeqCst),
            receive_us: self.receive_us.load(Ordering::SeqCst),
            unclocked_detection_us: self.unclocked_detection_us.load(Ordering::SeqCst),
        }
    }
    fn clear(&self) {
        self.ordinal.store(0, Ordering::SeqCst);
        self.receive_us.store(0, Ordering::SeqCst);
        self.unclocked_detection_us.store(0, Ordering::SeqCst);
    }
}
#[derive(Default)]
struct Cell {
    users: AtomicU64,
    epoch: AtomicU64,
    boundary: Boundary,
}
struct Lease<'a>(&'a Cell);
impl Drop for Lease<'_> {
    fn drop(&mut self) {
        self.0.users.fetch_sub(1, Ordering::SeqCst);
    }
}
impl Cell {
    fn enter(&self) -> Option<Lease<'_>> {
        self.users
            .fetch_update(Ordering::SeqCst, Ordering::SeqCst, |n| {
                (n < REPLACING - 1).then(|| n + 1)
            })
            .ok()
            .map(|_| Lease(self))
    }
    fn claim(&self, epoch: u64) -> bool {
        let owner = self.epoch.load(Ordering::SeqCst);
        if owner == epoch {
            return true;
        }
        if owner > epoch
            || self
                .users
                .compare_exchange(0, REPLACING, Ordering::SeqCst, Ordering::SeqCst)
                .is_err()
        {
            return false;
        }
        // No old lease can mutate this slot until the replacement is complete.
        let current = self.epoch.load(Ordering::SeqCst);
        let allowed = current <= epoch;
        if current < epoch {
            self.boundary.clear();
            self.epoch.store(epoch, Ordering::SeqCst);
        }
        self.users.store(0, Ordering::SeqCst);
        allowed
    }
}
#[derive(Default)]
pub(super) struct EpochGaps {
    cells: [Cell; SLOTS],
    unknown: Boundary,
}
impl EpochGaps {
    fn cell(&self, epoch: u64) -> &Cell {
        &self.cells[(epoch & (SLOTS as u64 - 1)) as usize]
    }
    pub fn prepare(&self, epoch: u64) -> Option<GapRead> {
        if epoch == 0 || !self.cell(epoch).claim(epoch) {
            return None;
        }
        self.read(epoch)
    }
    pub fn read(&self, epoch: u64) -> Option<GapRead> {
        let mut result = self.unknown.read();
        if epoch > 0 {
            let cell = self.cell(epoch);
            let _lease = cell.enter()?;
            let owner = cell.epoch.load(Ordering::SeqCst);
            if owner != 0 && owner != epoch {
                return None;
            }
            if owner == epoch {
                let scoped = cell.boundary.read();
                result.ordinal = result.ordinal.max(scoped.ordinal);
                result.receive_us = result.receive_us.max(scoped.receive_us);
                result.unclocked_detection_us = result
                    .unclocked_detection_us
                    .max(scoped.unclocked_detection_us);
            }
        }
        Some(result)
    }
    pub fn observe(&self, epoch: u64, ordinal: u64, receive: u64, detected: u64) -> bool {
        let cell = self.cell(epoch);
        if epoch == 0 || !cell.claim(epoch) {
            return false;
        }
        let Some(_lease) = cell.enter() else {
            return false;
        };
        if cell.epoch.load(Ordering::SeqCst) != epoch {
            return false;
        }
        cell.boundary.observe(ordinal, receive, detected);
        true
    }
    pub fn observe_unknown(&self, ordinal: u64, receive: u64, detected: u64) {
        self.unknown.observe(ordinal, receive, detected);
    }
}

#[cfg(test)]
#[path = "gaps_spec.rs"]
mod spec;
