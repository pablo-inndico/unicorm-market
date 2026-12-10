//! Fixed-size diagnostic evidence, never a replacement for wall-clock gates.

#[path = "processing_timing_spec/actual_owner.rs"]
pub(crate) mod actual_owner;
#[path = "processing_timing_spec/arrival.rs"]
pub(crate) mod arrival;

use v2_market_observation::ObservationFamily;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct ProcessingSample {
    pub family: ObservationFamily,
    pub sequence: u64,
    pub receive_time_us: u64,
    pub queue_age_us: u32,
    pub wall_us: u32,
    pub cpu_us: u64,
}

#[derive(Debug, Default)]
pub(super) struct ProcessingTiming {
    pub count: u64,
    pub worst_wall: Option<ProcessingSample>,
    pub worst_cpu: Option<ProcessingSample>,
}

impl ProcessingTiming {
    pub fn observe(&mut self, sample: ProcessingSample) {
        self.count = self.count.checked_add(1).expect("diagnostic sample count");
        if self
            .worst_wall
            .is_none_or(|old| sample.wall_us > old.wall_us)
        {
            self.worst_wall = Some(sample);
        }
        if self.worst_cpu.is_none_or(|old| sample.cpu_us > old.cpu_us) {
            self.worst_cpu = Some(sample);
        }
    }
}

#[test]
fn diagnostic_retains_correlated_wall_and_cpu_maxima_without_hiding_wait() {
    let waiting = ProcessingSample {
        family: ObservationFamily::ExecutedTrade,
        sequence: 10,
        receive_time_us: 1_005,
        queue_age_us: 40,
        wall_us: 5_988,
        cpu_us: 7,
    };
    let cpu_heavy = ProcessingSample {
        sequence: 11,
        wall_us: 900,
        cpu_us: 800,
        ..waiting
    };
    let mut timing = ProcessingTiming::default();
    timing.observe(waiting);
    timing.observe(cpu_heavy);
    assert_eq!(timing.count, 2);
    assert_eq!(timing.worst_wall, Some(waiting));
    assert_eq!(timing.worst_cpu, Some(cpu_heavy));
    assert!(
        timing.worst_wall.unwrap().wall_us >= 5_000,
        "low CPU must not turn a failed wall sample into a pass"
    );
}

#[test]
fn empty_equal_and_cpu_enclosing_samples_remain_literal_and_fixed_size() {
    assert!(std::mem::size_of::<ProcessingTiming>() <= 256);
    let mut timing = ProcessingTiming::default();
    assert_eq!(timing.count, 0);
    assert!(timing.worst_wall.is_none());
    let first = ProcessingSample {
        family: ObservationFamily::ReferencePrice,
        sequence: 1,
        receive_time_us: 1,
        queue_age_us: 0,
        wall_us: 0,
        cpu_us: 2, // CPU interval also encloses wall-clock read overhead.
    };
    timing.observe(first);
    timing.observe(ProcessingSample {
        sequence: 2,
        ..first
    });
    assert_eq!(timing.count, 2);
    assert_eq!(timing.worst_wall, Some(first));
    assert_eq!(timing.worst_cpu, Some(first));
}

#[cfg(unix)]
#[test]
fn actual_sleep_remains_visible_in_the_original_wall_measurement() {
    let cpu_start = super::handoff_cpu_started();
    let wall_start = std::time::Instant::now();
    std::thread::sleep(std::time::Duration::from_millis(12));
    let wall_us = super::narrow_latency(wall_start.elapsed().as_micros());
    let cpu_us = super::handoff_cpu_elapsed_us(cpu_start);
    let mut timing = ProcessingTiming::default();
    timing.observe(ProcessingSample {
        family: ObservationFamily::ExecutedTrade,
        sequence: 1,
        receive_time_us: 1,
        queue_age_us: 0,
        wall_us,
        cpu_us,
    });
    assert_eq!(timing.worst_wall.unwrap().wall_us, wall_us);
    assert!(
        wall_us >= 12_000,
        "sleep must remain in wall evidence, never subtracted as CPU"
    );
}

#[cfg(unix)]
#[path = "processing_timing_spec/body_owner.rs"]
pub(crate) mod body_owner;

#[cfg(unix)]
#[path = "processing_timing_spec/driver.rs"]
pub(crate) mod driver;

#[cfg(unix)]
#[path = "processing_timing_spec/queue_owner.rs"]
pub(crate) mod queue_owner;

#[cfg(unix)]
#[path = "processing_timing_spec/all_owner.rs"]
pub(crate) mod all_owner;

#[cfg(unix)]
#[path = "processing_timing_spec/rpi_level_allocation_spec.rs"]
mod rpi_level_allocation;
