//! The original actual60s joint-load gate; no accepted earlier case is rerun.
use super::fixture::Fixture;
use super::{Kernel, ObservationPipeline, f1, inputs, ownership, reference, rpi_source};
use crate::observation_pipeline_spec::processing_timing_spec::all_owner;
use std::time::{Duration, Instant};
#[path = "campaign_spec/capture_coverage_spec.rs"]
mod capture_coverage;
#[path = "campaign_spec/close_spec.rs"]
mod close;
#[path = "campaign_spec/drain_diagnostic_spec.rs"]
mod drain_diagnostic;
#[path = "campaign_spec/fixture_spec.rs"]
mod fixture;
#[path = "campaign_spec/pump_spec.rs"]
mod pump;
#[path = "campaign_spec/sources_spec.rs"]
mod sources;
#[path = "campaign_spec/verify_spec.rs"]
mod verify;
const SELECTOR: &str = "observation_pipeline::lifecycle::setup::joint_credentials_spec::joint_load_spec::recording::campaign::actual_sixty_second_joint_saturation_preserves_original_budgets";
pub(super) const STACK_BYTES: usize = 128 * 1024;
pub(super) fn wait(deadline: Instant, cancel: &std::sync::atomic::AtomicBool) -> bool {
    while Instant::now() < deadline {
        if cancel.load(std::sync::atomic::Ordering::Acquire) {
            return false;
        }
        std::thread::sleep(
            deadline
                .saturating_duration_since(Instant::now())
                .min(Duration::from_micros(100)),
        );
    }
    !cancel.load(std::sync::atomic::Ordering::Acquire)
}
#[test]
#[ignore = "isolated actual60s full original9.5 measurement gate"]
fn actual_sixty_second_joint_saturation_preserves_original_budgets() {
    assert!(!cfg!(debug_assertions), "release artifact required");
    crate::observation_pipeline_spec::diagnostic_unit_child(SELECTOR, || {
        let profile = super::super::super::Profile::begin();
        let (mut f, mut gate) = fixture::start();
        super::public_inputs::pulse(&mut f);
        let epoch = Instant::now();
        all_owner::arm(epoch);
        let counts = pump::run(&f, &mut gate, &profile, epoch);
        let final_status = verify::drain(&mut f, &counts);
        profile.checkpoint();
        let failures = close::finish(f, &gate, &counts, final_status);
        println!("JOINT_DEFERRED_FAILURES {failures:?}");
        let (live, peak, calls, bytes) = profile.statistics();
        println!(
            "JOINT_ALLOCATIONS calls={calls} allocated_bytes={bytes} final_live={live} peak={peak} producer_stacks={}",
            2 * STACK_BYTES
        );
        let live_ok = live + 2 * STACK_BYTES < 64 * 1024 * 1024;
        let peak_ok = peak + 2 * STACK_BYTES < 96 * 1024 * 1024;
        println!(
            "JOINT_FINAL_MEMORY live_with_stacks={} peak_with_stacks={} live_ok={live_ok} peak_ok={peak_ok} diagnostic_failures_charged=true process_rss=false",
            live + 2 * STACK_BYTES,
            peak + 2 * STACK_BYTES
        );
        assert!(live_ok);
        assert!(peak_ok);
        profile.finish();
        assert!(
            failures.is_empty(),
            "joint numerical/accounting gates failed: {failures:?}"
        );
    });
}
