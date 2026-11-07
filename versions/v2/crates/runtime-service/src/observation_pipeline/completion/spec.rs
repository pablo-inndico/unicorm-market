use super::*;
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

#[test]
fn bounded_failure_preserves_utf8_without_retaining_unbounded_input() {
    let reason = BoundedFailure::new(&"€".repeat(10_000));
    assert_eq!(reason.as_str().len(), 2_046);
    assert!(std::mem::size_of::<BoundedFailure>() <= 2_056);
    assert_eq!(BoundedFailure::new("").as_str(), "unspecified failure");
}

#[test]
fn failure_slot_is_first_cause_only_and_never_waits_for_another_writer() {
    let slot = Arc::new(FailureSlot::new());
    let (entered, wait_entered) = mpsc::sync_channel(1);
    let (release, wait_release) = mpsc::sync_channel(1);
    struct Release(mpsc::SyncSender<()>);
    impl Drop for Release {
        fn drop(&mut self) {
            let _ = self.0.try_send(());
        }
    }
    let release = Release(release);
    let writer_slot = slot.clone();
    let writer = std::thread::spawn(move || {
        writer_slot.record_observed(BoundedFailure::new("first"), || {
            entered.send(()).unwrap();
            wait_release.recv_timeout(Duration::from_secs(2)).unwrap();
        })
    });
    wait_entered.recv_timeout(Duration::from_secs(2)).unwrap();
    assert!(slot.has_failure());
    assert_eq!(slot.read(), FailureRead::Delayed);
    assert!(!slot.record(BoundedFailure::new("second")));
    drop(release);
    let deadline = Instant::now() + Duration::from_secs(2);
    while !writer.is_finished() {
        assert!(Instant::now() < deadline);
        std::thread::yield_now();
    }
    assert!(writer.join().unwrap());
    assert_eq!(
        slot.read(),
        FailureRead::Ready(BoundedFailure::new("first"))
    );
}

#[test]
fn dropping_a_release_signal_without_successful_teardown_never_releases_payload() {
    let (probe, signal) = ReleaseProbe::pair();
    assert!(!probe.is_released());
    drop(signal);
    assert!(!probe.is_released(), "unwind is not successful teardown");
    let (probe, signal) = ReleaseProbe::pair();
    signal.publish_after_teardown();
    assert!(probe.is_released());
}

#[test]
fn actual_join_disposition_is_not_synthesized_by_dropping_its_publisher() {
    let (receipt, publisher) = JoinReceipt::pair();
    assert!(receipt.read().is_none());
    drop(publisher);
    assert!(receipt.read().is_none());
    let (receipt, publisher) = JoinReceipt::pair();
    publisher.publish(JoinDisposition::NotSpawned(Ok(())));
    assert_eq!(receipt.read(), Some(&JoinDisposition::NotSpawned(Ok(()))));
}

#[test]
fn actual_join_cleanup_and_success_are_three_different_facts() {
    let reason = BoundedFailure::new("recorder failed");
    let incomplete = ActorExit::incomplete(reason);
    assert!(!incomplete.cleanup_complete());
    assert_eq!(incomplete.result(), Err(reason));
    let cleaned = ActorExit::after_cleanup(Err(reason), RecoveryWitness::for_test());
    assert!(cleaned.cleanup_complete());
    assert_eq!(JoinDisposition::Joined(cleaned).result(), Err(reason));
}

#[test]
fn weak_count_zero_cannot_replace_a_completed_payload_destruction_witness() {
    struct Payload {
        data: Option<Vec<u8>>,
        signal: Option<ReleaseSignal>,
        entered: mpsc::SyncSender<()>,
        release: std::sync::Mutex<mpsc::Receiver<()>>,
    }
    impl Drop for Payload {
        fn drop(&mut self) {
            let _ = self.entered.send(());
            if self
                .release
                .get_mut()
                .unwrap()
                .recv_timeout(Duration::from_secs(2))
                .is_ok()
            {
                drop(self.data.take());
                self.signal.take().unwrap().publish_after_teardown();
            }
        }
    }
    let (probe, signal) = ReleaseProbe::pair();
    let (entered, wait_entered) = mpsc::sync_channel(1);
    let (release, wait_release) = mpsc::sync_channel(1);
    struct Release(mpsc::SyncSender<()>);
    impl Drop for Release {
        fn drop(&mut self) {
            let _ = self.0.try_send(());
        }
    }
    let release = Release(release);
    let payload = Arc::new(Payload {
        data: Some(vec![1; 4_096]),
        signal: Some(signal),
        entered,
        release: std::sync::Mutex::new(wait_release),
    });
    let weak = Arc::downgrade(&payload);
    let dropper = std::thread::spawn(move || drop(payload));
    wait_entered.recv_timeout(Duration::from_secs(2)).unwrap();
    assert_eq!(weak.strong_count(), 0);
    assert!(weak.upgrade().is_none());
    assert!(
        !probe.is_released(),
        "payload destructor still owns its allocation"
    );
    drop(release);
    let deadline = Instant::now() + Duration::from_secs(2);
    while !dropper.is_finished() {
        assert!(Instant::now() < deadline);
        std::thread::yield_now();
    }
    dropper.join().unwrap();
    assert!(probe.is_released());
}
