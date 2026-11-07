use super::super::*;
use v2_runtime_core::{SettingsCandidate, SettingsPort};

#[test]
fn source_clone_keeps_sender_allocation_fence_closed_after_receiver_teardown() {
    let settings = SettingsPort::new()
        .apply(SettingsCandidate::minimal("BTCUSDT"))
        .unwrap();
    let (ingress, receiver) = ObservationIngress::bounded(settings);
    let source = ingress.clone();
    let probe = ingress.release_probe();
    drop(receiver);
    drop(ingress);
    assert!(
        !probe.is_released(),
        "source clone lost sender allocation ownership"
    );
    drop(source);
    assert!(probe.is_released());
}

#[test]
fn zero_strong_count_during_real_final_source_drop_cannot_publish_destruction() {
    use std::{
        sync::atomic::{AtomicBool, Ordering},
        time::{Duration, Instant},
    };
    let settings = SettingsPort::new()
        .apply(SettingsCandidate::minimal("BTCUSDT"))
        .unwrap();
    let (ingress, receiver) = ObservationIngress::bounded(settings);
    let entered = Arc::new(AtomicBool::new(false));
    let release = Arc::new(AtomicBool::new(false));
    ingress.observe_final_drop_for_test(entered.clone(), release.clone());
    let weak = Arc::downgrade(&ingress.partitions);
    let probe = ingress.release_probe();
    drop(receiver);
    let worker = std::thread::spawn(move || drop(ingress));
    struct Cleanup {
        release: Arc<AtomicBool>,
        worker: Option<std::thread::JoinHandle<()>>,
    }
    impl Drop for Cleanup {
        fn drop(&mut self) {
            self.release.store(true, Ordering::Release);
            if let Some(worker) = self.worker.take() {
                let _ = worker.join();
            }
        }
    }
    let cleanup = Cleanup {
        release,
        worker: Some(worker),
    };
    let deadline = Instant::now() + Duration::from_secs(2);
    while !entered.load(Ordering::Acquire) {
        assert!(Instant::now() < deadline);
        std::thread::yield_now();
    }
    assert_eq!(weak.strong_count(), 0);
    assert!(
        !probe.is_released(),
        "count-only fence passed live sender/Vec teardown"
    );
    drop(cleanup);
    assert!(probe.is_released());
}
