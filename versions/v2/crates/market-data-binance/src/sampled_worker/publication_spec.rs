use super::*;
use std::sync::mpsc;

fn channel() -> (SyncSender<u64>, SampledWorkerHandle<u64>) {
    let (sender, receiver) = sync_channel(SAMPLE_QUEUE_CAPACITY);
    let (cancellation, _) = watch::channel(false);
    (
        sender,
        SampledWorkerHandle {
            receiver,
            cancellation,
            join: None,
            status: Arc::new(Mutex::new(initial_status(
                "publication",
                SampledWorkerStatusSeed::new(1, 0, 1),
            ))),
            queue_depth: Arc::new(AtomicUsize::new(0)),
        },
    )
}

#[test]
fn receiver_at_send_boundary_cannot_underflow_or_publish_stale_occupancy() {
    let (sender, handle) = channel();
    assert!(publish_observed(
        &sender,
        7,
        &handle.status,
        &handle.queue_depth,
        |_, _| panic!("unexpected refusal"),
        (
            || {
                assert_eq!(
                    handle.try_recv().unwrap(),
                    None,
                    "transaction owns output until accounting commits"
                );
            },
            || {}
        )
    ));
    assert_eq!(handle.try_recv().unwrap(), Some(7));
    assert_eq!(handle.status().queue_depth, 0);
    assert_eq!(handle.queue_depth.load(Ordering::Acquire), 0);
    assert_eq!(handle.status().queue_high_water, 1);
}

#[test]
fn full_and_disconnected_keep_exact_occupancy_and_original_return_behavior() {
    let (sender, handle) = channel();
    for n in 0..32 {
        assert!(publish(
            &sender,
            n,
            &handle.status,
            &handle.queue_depth,
            |_, _| {}
        ));
    }
    assert!(publish(
        &sender,
        33,
        &handle.status,
        &handle.queue_depth,
        |v, reason| {
            assert_eq!(*v, 33);
            assert_eq!(reason, SampledOutputRefusal::Full);
            assert!(handle.status.try_lock().is_ok());
        }
    ));
    assert_eq!(handle.status().queue_depth, 32);
    assert_eq!(handle.status().queue_high_water, 32);
    assert_eq!(handle.status().dropped_outputs, 1);
    assert_eq!(handle.status().state, SampledWorkerState::Saturated);
    let status = handle.status.clone();
    let depth = handle.queue_depth.clone();
    drop(handle);
    assert!(!publish(&sender, 34, &status, &depth, |v, reason| {
        assert_eq!(*v, 34);
        assert_eq!(reason, SampledOutputRefusal::Disconnected);
        assert!(status.try_lock().is_ok());
    }));
    assert_eq!(depth.load(Ordering::Acquire), 32);
}

#[test]
fn consumer_removal_and_accounting_precede_a_refill_from_a_full_queue() {
    let (sender, handle) = channel();
    for n in 0..32 {
        assert!(publish(
            &sender,
            n,
            &handle.status,
            &handle.queue_depth,
            |_, _| {}
        ));
    }
    let (contended, notice) = mpsc::sync_channel(1);
    let status = handle.status.clone();
    let depth = handle.queue_depth.clone();
    let mut producer = None;
    let mut observed_contention = false;
    let value = handle
        .try_recv_observed(|| {
            producer = Some(thread::spawn(move || {
                publish_observed(
                    &sender,
                    32,
                    &status,
                    &depth,
                    |_, _| {},
                    (
                        || {},
                        || {
                            let _ = contended.try_send(());
                        },
                    ),
                )
            }));
            observed_contention = notice.recv_timeout(Duration::from_secs(2)).is_ok();
        })
        .unwrap();
    assert!(producer.unwrap().join().unwrap());
    assert!(
        observed_contention,
        "actual publisher must defer behind receive/accounting transaction"
    );
    assert_eq!(value, Some(0));
    assert_eq!(handle.status().queue_depth, 32);
    assert_eq!(handle.status().queue_high_water, 32);
    assert_eq!(handle.queue_depth.load(Ordering::Acquire), 32);
}

#[test]
fn poisoned_accounting_refuses_whole_output_without_a_channel_send() {
    let (sender, handle) = channel();
    let _ = std::panic::catch_unwind(|| {
        let _guard = handle.status.lock().unwrap();
        panic!("fixture accounting poison");
    });
    let called = std::cell::Cell::new(false);
    assert!(!publish(
        &sender,
        17,
        &handle.status,
        &handle.queue_depth,
        |output, reason| {
            assert_eq!(*output, 17);
            assert_eq!(reason, SampledOutputRefusal::AccountingUnavailable);
            called.set(true);
        }
    ));
    assert!(called.get());
    assert_eq!(handle.receiver.try_recv(), Err(TryRecvError::Empty));
    assert!(handle.try_recv().is_err());
}
