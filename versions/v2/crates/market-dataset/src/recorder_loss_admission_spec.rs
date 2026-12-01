//! Rejected data retains exact loss attribution without retaining discarded payloads.
use super::*;
use std::{
    path::PathBuf,
    sync::{
        atomic::AtomicU64,
        mpsc::{Receiver, sync_channel},
    },
    time::Duration,
};
use v2_runtime_core::{SettingsCandidate, SettingsPort};

#[path = "recorder_gap_attribution_spec.rs"]
mod gap_attribution_spec;

struct Fixture {
    root: PathBuf,
    recorder: Option<AsyncDatasetRecorder>,
    receive: Receiver<RecorderCommand>,
}
impl Fixture {
    fn new(physical_capacity: usize) -> Self {
        static SERIAL: AtomicU64 = AtomicU64::new(0);
        let root = std::env::temp_dir().join(format!(
            "v2-loss-admission-{}-{}",
            std::process::id(),
            SERIAL.fetch_add(1, Ordering::Relaxed)
        ));
        assert!(!root.exists());
        let settings = SettingsPort::new()
            .apply(SettingsCandidate::minimal("BTCUSDT"))
            .unwrap();
        let mut recorder = AsyncDatasetRecorder::start(settings, root.clone()).unwrap();
        // The real worker is joined before the deliberately non-consuming test lane exists.
        drop(recorder.sender.take());
        recorder.worker.take().unwrap().join().unwrap();
        let (sender, receive) = sync_channel(physical_capacity);
        recorder.sender = Some(sender);
        recorder.capacity.store(1, Ordering::Relaxed);
        Self {
            root,
            recorder: Some(recorder),
            receive,
        }
    }
    fn recorder(&self) -> &AsyncDatasetRecorder {
        self.recorder.as_ref().unwrap()
    }
    fn occupy(&self) {
        self.recorder().try_record(DatasetRecord::loss_marker(
            "test-blocker",
            1,
            "BTCUSDT",
            1,
            1,
            1,
        ));
        assert_eq!(self.recorder().depth.load(Ordering::Relaxed), 1);
    }
    fn pop(&self) -> RecorderCommand {
        self.receive.recv_timeout(Duration::from_secs(1)).unwrap()
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        drop(self.recorder.take());
        std::fs::remove_dir_all(&self.root).unwrap();
    }
}
fn input() -> DatasetRecord {
    let mut r = DatasetRecord::loss_marker("original", 1, "BTCUSDT", 102, 17, 19);
    r.record_type = "normalized_market_event".into();
    r.event_family = "trade".into();
    r.source = "binance-usdm".into();
    r.source_generation = 7;
    r.sequence_first = 41;
    r.sequence = 43;
    r.previous_sequence = Some(40);
    r.event_time_us = 101;
    r.loss_stage = None;
    r.loss_count = 0;
    r.payload_json = format!("{{\"raw\":\"{}\"}}", "x".repeat(1024 * 1024));
    r
}
#[test]
fn rejected_payload_is_compacted_before_the_loss_queue() {
    let f = Fixture::new(2);
    f.occupy();
    let original = input();
    let expected = DatasetRecord::loss_marker_from_record(&original, "recorder-handoff", 1);
    let started = Instant::now();
    f.recorder().try_record(original);
    assert!(started.elapsed() < Duration::from_millis(50));
    assert!(matches!(f.pop(), RecorderCommand::Record(..)));
    let RecorderCommand::Loss(queued, _) = f.pop() else {
        panic!("expected existing Loss lane")
    };
    assert!(
        queued.payload_json.capacity() < 1024,
        "loss lane retained discarded raw payload"
    );
    assert_eq!(*queued, expected);
    // The unchanged worker converts Loss again; its persisted value must be identical.
    assert_eq!(
        DatasetRecord::loss_marker_from_record(&queued, "recorder-handoff", 1),
        expected
    );
    assert_eq!(f.recorder().drops.load(Ordering::Relaxed), 1);
    assert_eq!(f.recorder().depth.load(Ordering::Relaxed), 1);
    assert_eq!(f.recorder().loss_overflows.load(Ordering::Relaxed), 0);
}
#[test]
fn full_loss_lane_preserves_overflow_and_ordinary_depth_accounting() {
    let f = Fixture::new(1);
    f.occupy();
    let started = Instant::now();
    f.recorder().try_record(input());
    assert!(started.elapsed() < Duration::from_millis(50));
    assert_eq!(f.recorder().drops.load(Ordering::Relaxed), 1);
    assert_eq!(f.recorder().loss_overflows.load(Ordering::Relaxed), 1);
    assert_eq!(f.recorder().depth.load(Ordering::Relaxed), 1);
    assert!(matches!(f.pop(), RecorderCommand::Record(..)));
    assert!(f.receive.try_recv().is_err());
}
