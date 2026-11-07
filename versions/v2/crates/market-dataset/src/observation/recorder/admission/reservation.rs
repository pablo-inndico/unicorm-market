use std::sync::atomic::Ordering;

use crate::observation::RecorderStatus;

/// Owns only acquired queue counters until ownership passes to the worker.
pub(super) struct Reservation<'a> {
    status: &'a RecorderStatus,
    pub(super) item_depth: usize,
    pub(super) byte_depth: usize,
    bytes: usize,
    committed: bool,
}

impl<'a> Reservation<'a> {
    pub(super) fn item(status: &'a RecorderStatus) -> Option<Self> {
        let previous = status
            .depth
            .fetch_update(Ordering::AcqRel, Ordering::Relaxed, |depth| {
                (depth < status.capacity).then_some(depth + 1)
            })
            .ok()?;
        Some(Self {
            status,
            item_depth: previous + 1,
            byte_depth: 0,
            bytes: 0,
            committed: false,
        })
    }

    pub(super) fn reserve_bytes(&mut self, charge: usize) -> bool {
        match self
            .status
            .bytes
            .fetch_update(Ordering::AcqRel, Ordering::Relaxed, |bytes| {
                bytes
                    .checked_add(charge)
                    .filter(|next| *next <= self.status.byte_capacity)
            }) {
            Ok(previous) => {
                self.bytes += charge;
                self.byte_depth = previous + charge;
                true
            }
            Err(_) => false,
        }
    }

    pub(super) fn commit(mut self) {
        self.committed = true;
    }
}

impl Drop for Reservation<'_> {
    fn drop(&mut self) {
        if !self.committed {
            if self.bytes != 0 {
                self.status.bytes.fetch_sub(self.bytes, Ordering::Relaxed);
            }
            self.status.depth.fetch_sub(1, Ordering::Relaxed);
        }
    }
}
