use std::{
    fs,
    sync::{Arc, RwLock},
    time::{Duration, Instant},
};

use v2_market_dataset::AsyncDatasetRecorder;
use v2_runtime_core::{SettingsCandidate, SettingsPort};

use crate::observation_pipeline::rpi_depth_recorder::{
    RpiDepthRecorderContext, RpiDepthRecorderLink,
};

#[test]
fn status_contention_start_and_rotation_never_wait_on_recorder_io() {
    let port = SettingsPort::new();
    let mut candidate = SettingsCandidate::minimal("BTCUSDT");
    candidate.observation_policy.rpi_depth_source = true;
    candidate.observation_policy.companion_recording_enabled = true;
    let settings = port.apply(candidate.clone()).unwrap();
    let root = std::env::temp_dir().join(format!(
        "v2-rpi-recorder-lifecycle-{}-{}",
        std::process::id(),
        monotonic_label()
    ));
    let base = AsyncDatasetRecorder::start(settings.clone(), root.clone()).unwrap();
    let status = Arc::new(RwLock::new(base.status()));
    let mut link = RpiDepthRecorderLink::new(RpiDepthRecorderContext::linked(
        root.clone(),
        Some(Arc::clone(&status)),
    ));

    let status_guard = status.write().unwrap();
    let started = Instant::now();
    link.tick(&settings);
    assert!(started.elapsed() < Duration::from_millis(50));
    assert!(!link.ready(&settings));
    drop(status_guard);

    let started = Instant::now();
    link.tick(&settings);
    assert!(started.elapsed() < Duration::from_millis(50));
    let deadline = Instant::now() + Duration::from_secs(2);
    while !link.ready(&settings) && Instant::now() < deadline {
        link.tick(&settings);
        std::thread::sleep(Duration::from_millis(1));
    }
    assert!(link.ready(&settings));

    candidate.stale_after_us += 1;
    let rotated = port.apply(candidate).unwrap();
    let started = Instant::now();
    link.tick(&rotated);
    assert!(started.elapsed() < Duration::from_millis(50));
    assert!(!link.ready(&rotated));

    link.shutdown();
    drop(base);
    fs::remove_dir_all(root).unwrap();
}

fn monotonic_label() -> u128 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos()
}
