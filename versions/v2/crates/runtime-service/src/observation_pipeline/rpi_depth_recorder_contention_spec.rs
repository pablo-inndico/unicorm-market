//! A busy base-status lock is not evidence of a different capture.
use super::*;
use std::{
    path::PathBuf,
    sync::{
        Arc, RwLock,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};
use v2_market_dataset::{AsyncDatasetRecorder, DatasetRecorderStatus};
use v2_runtime_core::{SettingsCandidate, SettingsPort};
struct Fixture {
    root: PathBuf,
    base: Option<AsyncDatasetRecorder>,
    link: RpiDepthRecorderLink,
    status: Arc<RwLock<DatasetRecorderStatus>>,
    settings: SharedSettingsSnapshot,
    port: SettingsPort,
}
impl Fixture {
    fn new() -> Self {
        static SERIAL: AtomicU64 = AtomicU64::new(0);
        let root = std::env::temp_dir().join(format!(
            "v2-rpi-active-contention-{}-{}",
            std::process::id(),
            SERIAL.fetch_add(1, Ordering::Relaxed)
        ));
        assert!(!root.exists());
        let port = SettingsPort::new();
        let mut c = SettingsCandidate::minimal("BTCUSDT");
        c.observation_policy.rpi_depth_source = true;
        c.observation_policy.companion_recording_enabled = true;
        let settings = port.apply(c).unwrap();
        let base = AsyncDatasetRecorder::start(settings.clone(), root.join("base")).unwrap();
        let status = Arc::new(RwLock::new(base.status()));
        let link = RpiDepthRecorderLink::new(
            super::super::rpi_depth_recorder::RpiDepthRecorderContext::linked(
                root.join("companion"),
                Some(status.clone()),
            ),
        );
        let mut f = Self {
            root,
            base: Some(base),
            link,
            status,
            settings,
            port,
        };
        let deadline = Instant::now() + Duration::from_secs(5);
        while !f.link.ready(&f.settings) {
            assert!(
                Instant::now() < deadline,
                "native recorder startup deadline"
            );
            f.link.tick(&f.settings);
            std::thread::sleep(Duration::from_millis(1));
        }
        assert!(f.link.active.is_some());
        f
    }
    fn prompt_tick(&mut self, s: SharedSettingsSnapshot) {
        let started = Instant::now();
        self.link.tick(&s);
        assert!(
            started.elapsed() < Duration::from_millis(50),
            "base-status contention must not block"
        );
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        self.link.shutdown();
        drop(self.base.take());
        std::fs::remove_dir_all(&self.root).unwrap();
    }
}
#[test]
fn active_capture_survives_temporary_base_status_contention() {
    let mut f = Fixture::new();
    let status = f.status.clone();
    let original = f.link.active.as_ref().unwrap().base.clone();
    let held = status.write().unwrap();
    f.prompt_tick(f.settings.clone());
    assert!(
        f.link.active.is_some(),
        "temporary base-status contention retired an active capture"
    );
    assert_eq!(f.link.active.as_ref().unwrap().base, original);
    assert!(f.link.closing.is_none() && f.link.starting.is_none());
    drop(held);
    f.prompt_tick(f.settings.clone());
    assert!(f.link.ready(&f.settings));
}
#[test]
fn settings_rotation_still_retires_during_contention() {
    let mut f = Fixture::new();
    let status = f.status.clone();
    let held = status.write().unwrap();
    let mut c = f.settings.candidate().clone();
    c.stale_after_us += 1;
    let rotated = f.port.apply(c).unwrap();
    f.prompt_tick(rotated.clone());
    assert!(f.link.active.is_none() && !f.link.ready(&rotated));
    drop(held);
}
#[test]
fn observed_unavailable_base_still_retires() {
    let mut f = Fixture::new();
    f.status.write().unwrap().capture_run_id.clear();
    f.prompt_tick(f.settings.clone());
    assert!(f.link.active.is_none());
}
#[test]
fn observed_changed_capture_still_retires() {
    let mut f = Fixture::new();
    f.status
        .write()
        .unwrap()
        .capture_run_id
        .push_str("-replacement");
    f.prompt_tick(f.settings.clone());
    assert!(f.link.active.is_none());
}
#[test]
fn poisoned_base_status_still_retires() {
    let mut f = Fixture::new();
    let status = f.status.clone();
    assert!(
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _held = status.write().unwrap();
            panic!("intentional base-status poison");
        }))
        .is_err()
    );
    f.prompt_tick(f.settings.clone());
    assert!(f.link.active.is_none());
}
