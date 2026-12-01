//! TEST ONLY: reuse the sole original allocator, scoped to one native process.
use super::{ALLOCATOR_LIVE_BYTES, LOAD_HIGH_WATER_BYTES, MEASURE_LOAD_ALLOCATIONS};
use std::sync::atomic::Ordering;

/// Starts before any fixture worker, queue or temporary supervisor is created.
pub(crate) struct Profile {
    baseline: usize,
    prior: bool,
}
impl Profile {
    pub(crate) fn begin() -> Self {
        let baseline = ALLOCATOR_LIVE_BYTES.load(Ordering::Acquire);
        let prior = MEASURE_LOAD_ALLOCATIONS.swap(true, Ordering::AcqRel);
        assert!(!prior, "nested joint fixture allocation profile");
        LOAD_HIGH_WATER_BYTES.store(baseline, Ordering::Release);
        Self { baseline, prior }
    }
    /// Read-only actual allocator counters; no assertion or state reset while blocked.
    pub(crate) fn statistics(&self) -> (usize, usize, usize, usize) {
        use super::{LOAD_ALLOCATED_BYTES, LOAD_ALLOCATION_CALLS};
        let (fixed, stacks) =
            crate::observation_pipeline::ObservationPipeline::native_custody_memory_charge_for_test(
            );
        let fixed = fixed + v2_market_dataset::RpiDepthWriterProbe::STATIC_BYTES;
        (
            ALLOCATOR_LIVE_BYTES
                .load(Ordering::Acquire)
                .saturating_sub(self.baseline)
                + fixed
                + stacks,
            LOAD_HIGH_WATER_BYTES
                .load(Ordering::Acquire)
                .saturating_sub(self.baseline)
                + fixed
                + stacks,
            LOAD_ALLOCATION_CALLS.load(Ordering::Acquire),
            LOAD_ALLOCATED_BYTES.load(Ordering::Acquire),
        )
    }
    pub(crate) fn checkpoint(&self) {
        let live = ALLOCATOR_LIVE_BYTES
            .load(Ordering::Acquire)
            .saturating_sub(self.baseline);
        let high = LOAD_HIGH_WATER_BYTES
            .load(Ordering::Acquire)
            .saturating_sub(self.baseline);
        let (fixed, stacks) =
            crate::observation_pipeline::ObservationPipeline::native_custody_memory_charge_for_test(
            );
        let fixed = fixed + v2_market_dataset::RpiDepthWriterProbe::STATIC_BYTES;
        println!(
            "JOINT_MEMORY=requested_live_bytes={live};requested_high_water_bytes={high};custody_charge_bytes={};combined_live_bytes={};combined_high_water_bytes={};auxiliary_stacks_excluded=true;process_rss=false",
            fixed + stacks,
            live + fixed + stacks,
            high + fixed + stacks
        );
        assert!(live + fixed + stacks < 64 * 1024 * 1024);
        assert!(high + fixed + stacks < 96 * 1024 * 1024);
    }
    pub(crate) fn finish(self) {
        self.checkpoint();
    }
}
impl Drop for Profile {
    fn drop(&mut self) {
        MEASURE_LOAD_ALLOCATIONS.store(self.prior, Ordering::Release);
    }
}
