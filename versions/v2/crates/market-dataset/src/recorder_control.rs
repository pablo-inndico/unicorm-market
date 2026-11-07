use std::sync::atomic::Ordering;

use crate::AsyncDatasetRecorder;

impl AsyncDatasetRecorder {
    pub(crate) fn reserve_depth(&self) -> u64 {
        self.depth.fetch_add(1, Ordering::Relaxed) + 1
    }

    pub(crate) fn observe_high_water(&self, reserved_depth: u64) {
        self.high_water.fetch_max(
            reserved_depth.min(self.capacity.load(Ordering::Relaxed)),
            Ordering::Relaxed,
        );
    }
}
