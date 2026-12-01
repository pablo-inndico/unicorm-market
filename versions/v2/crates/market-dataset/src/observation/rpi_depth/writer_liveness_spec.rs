//! Native partial publication must not depend on a future admission or shutdown.
use crate::{
    BaseCaptureRunId, RpiDepthRecord, RpiDepthRecorder, RpiDepthRecorderAdmission,
    RpiDepthRecorderConfig, read_rpi_depth_capture,
};
use std::{
    path::PathBuf,
    thread,
    time::{Duration, Instant},
};
use v2_market_observation::{RpiDepthLossCause, RpiDepthLossLineage};
use v2_runtime_core::{SettingsCandidate, SettingsPort, SharedSettingsSnapshot};

struct Fixture {
    root: PathBuf,
    settings: SharedSettingsSnapshot,
    base: BaseCaptureRunId,
}
impl Fixture {
    fn new(label: &str) -> Self {
        let root = std::env::temp_dir().join(format!("v2-rpi-live-{label}-{}", std::process::id()));
        std::fs::create_dir(&root).unwrap();
        Self {
            root,
            settings: SettingsPort::new()
                .apply(SettingsCandidate::minimal("BTCUSDT"))
                .unwrap(),
            base: BaseCaptureRunId::new(format!("liveness-{label}")).unwrap(),
        }
    }
    fn config(&self, item_capacity: usize, byte_capacity: usize) -> RpiDepthRecorderConfig {
        RpiDepthRecorderConfig {
            item_capacity,
            byte_capacity: byte_capacity + 64 * 1024,
            segment_max_bytes: 64 * 1024,
            retention_segments: 64,
            loss_lineage_capacity: 8,
        }
    }
    fn verify(&self, expected: &[RpiDepthRecord]) {
        let capture = read_rpi_depth_capture(
            &self.root,
            &self.base,
            self.settings.revision(),
            self.settings.fingerprint(),
        )
        .unwrap();
        assert_eq!(capture.records, expected);
        assert!(
            !capture.retention_truncated
                && capture.losses.is_empty()
                && capture.lineage_overflow == 0
        );
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.root).unwrap();
    }
}
fn record(n: u64) -> RpiDepthRecord {
    RpiDepthRecord::Loss(RpiDepthLossLineage {
        cause: RpiDepthLossCause::InvalidSnapshot,
        expected_previous_u: None,
        observed_pu: None,
        observed_first_u: None,
        observed_final_u: None,
        snapshot_update_id: Some(100 + n),
        source_generation: 1,
        apply_ordinal: n,
        transport_receive_time_us: 1000 + n,
        admission_time_us: 1010 + n,
    })
}
fn wait_for_committed(recorder: &RpiDepthRecorder, count: u64) -> bool {
    let deadline = Instant::now() + Duration::from_secs(1);
    loop {
        let status = recorder.pressure();
        if status.records >= count && status.depth == 0 && status.retained_bytes == 0 {
            return true;
        }
        if Instant::now() >= deadline {
            return false;
        }
        thread::sleep(Duration::from_micros(2000));
    }
}
fn exercise(label: &str, item_capacity: usize, byte_capacity: usize, count: usize) {
    let f = Fixture::new(label);
    let (recorder, gate) = RpiDepthRecorder::start_with_blocked_worker(
        f.root.clone(),
        f.settings.clone(),
        f.base.clone(),
        f.config(item_capacity, byte_capacity),
    )
    .unwrap();
    let mut expected: Vec<_> = (1..=count as u64).map(record).collect();
    for value in &expected {
        assert_eq!(
            recorder.try_record(value.clone(), f.settings.clone()),
            RpiDepthRecorderAdmission::Accepted
        );
    }
    let held = recorder.pressure();
    assert_eq!(held.records, 0);
    assert_eq!(held.depth, count);
    if label == "byte" {
        let row = super::super::encode_rpi_depth_row(&record(1)).unwrap();
        let charge = row.capacity() + std::mem::size_of::<super::RecorderMessage>() + 4;
        assert!(held.retained_bytes + charge > byte_capacity && held.depth < item_capacity);
    }
    gate.release();
    let progressed = wait_for_committed(&recorder, count as u64);
    if progressed {
        assert_eq!(recorder.pressure().depth, 0);
        assert_eq!(recorder.pressure().retained_bytes, 0);
        let next = record(100);
        assert_eq!(
            recorder.try_record(next.clone(), f.settings.clone()),
            RpiDepthRecorderAdmission::Accepted
        );
        expected.push(next);
    }
    // Always join and read the real capture before reporting a failed online predicate.
    recorder.close().unwrap();
    f.verify(&expected);
    assert!(
        progressed,
        "RPI {label} partial capture must commit while its sender remains open"
    );
    println!(
        "RPI_PARTIAL_LIVENESS case={label} committed_before_close=true credits_released=true readmission=true native_readback=true"
    );
}
#[test]
fn item_credit_exhaustion_commits_without_another_admission() {
    exercise("item", 4, 64 * 1024, 4);
}
#[test]
fn byte_credit_exhaustion_commits_without_another_admission() {
    let row = super::super::encode_rpi_depth_row(&record(1)).unwrap();
    let charge = row.capacity() + std::mem::size_of::<super::RecorderMessage>() + 4;
    exercise("byte", 16, charge * 3, 3);
}
#[test]
fn lone_partial_row_commits_without_another_admission() {
    exercise("lone", 16, 64 * 1024, 1);
}
#[test]
fn continuous_arrivals_do_not_restart_the_first_row_deadline() {
    let f = Fixture::new("continuous");
    let recorder = RpiDepthRecorder::start(
        f.root.clone(),
        f.settings.clone(),
        f.base.clone(),
        f.config(128, 1024 * 1024),
    )
    .unwrap();
    let mut expected = Vec::new();
    let mut committed_during_arrivals = false;
    for n in 1..=30 {
        let value = record(n);
        assert_eq!(
            recorder.try_record(value.clone(), f.settings.clone()),
            RpiDepthRecorderAdmission::Accepted
        );
        expected.push(value);
        committed_during_arrivals |= recorder.pressure().records > 0;
        thread::sleep(Duration::from_micros(20_000));
    }
    recorder.close().unwrap();
    f.verify(&expected);
    assert!(
        committed_during_arrivals,
        "continuous RPI arrivals must not postpone partial publication until close"
    );
    println!(
        "RPI_PARTIAL_LIVENESS case=continuous committed_during_arrivals=true native_readback=true"
    );
}
