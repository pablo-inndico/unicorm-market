//! TEST ONLY: requested Rust allocations, native wait and advisory ownership.
use super::*;
use crate::observation_pipeline::ingress::wake::{OwnerWake, RETAINED_BACKING_CHARGE, WakeSender};
use std::{
    sync::mpsc,
    thread::{self, JoinHandle},
};

struct OwnedThread<T>(Option<JoinHandle<T>>);
impl<T> OwnedThread<T> {
    fn join(mut self) -> thread::Result<T> {
        self.0.take().unwrap().join()
    }
}
impl<T> Drop for OwnedThread<T> {
    fn drop(&mut self) {
        if let Some(handle) = self.0.take() {
            let _ = handle.join();
        }
    }
}

#[test]
fn whole_weak_backing_survives_value_destruction_until_final_weak_drop() {
    let _warm = thread::current();
    let before = ALLOCATOR_LIVE_BYTES.load(Ordering::SeqCst);
    let strong = Arc::new(OwnerWake::default());
    let weak = Arc::downgrade(&strong);
    let requested = ALLOCATOR_LIVE_BYTES.load(Ordering::SeqCst) - before;
    assert!(requested > std::mem::size_of_val(&weak));
    assert!(requested <= RETAINED_BACKING_CHARGE);
    drop(strong);
    assert!(
        weak.upgrade().is_none(),
        "OwnerWake value must already be destroyed"
    );
    assert_eq!(
        ALLOCATOR_LIVE_BYTES.load(Ordering::SeqCst) - before,
        requested
    );
    drop(weak);
    assert_eq!(ALLOCATOR_LIVE_BYTES.load(Ordering::SeqCst), before);
    println!(
        "wake_backing_requested_bytes={requested} conservative_charge={RETAINED_BACKING_CHARGE}"
    );
}

#[test]
fn bound_owner_repeated_hints_allocate_zero_requested_rust_bytes() {
    let wake = OwnerWake::default();
    wake.bind_current().unwrap();
    let ((), calls) = count_local_handoff_allocations(|| {
        for _ in 0..10_000 {
            wake.notify();
            assert!(wake.take_pending());
        }
    });
    assert_eq!(
        calls, 0,
        "bound notification must not allocate on its steady path"
    );
}

#[test]
#[ignore = "bounded native ownership witness; run alone"]
fn foreign_binding_and_wait_reject_without_consuming_owner_hint() {
    let wake = Arc::new(OwnerWake::default());
    wake.bind_current().unwrap();
    wake.notify();
    let foreign = wake.clone();
    let worker = OwnedThread(Some(thread::spawn(move || {
        (foreign.bind_current(), foreign.wait_for(Duration::ZERO))
    })));
    let (binding, waiting) = worker.join().unwrap();
    assert!(binding.is_err());
    assert!(waiting.is_err());
    assert!(
        wake.take_pending(),
        "foreign wait consumed the real owner's hint"
    );
    assert_eq!(wake.bind_current(), Ok(()));
}

#[test]
#[ignore = "bounded native waiting witness; run alone"]
fn actual_wait_rechecks_accepted_data_before_long_fallback() {
    let wake = Arc::new(OwnerWake::default());
    let (sender, receiver) = mpsc::sync_channel(1);
    let sender = WakeSender::new(sender, wake.clone());
    let (ready_tx, ready_rx) = mpsc::sync_channel(1);
    let (done_tx, done_rx) = mpsc::sync_channel(1);
    let worker = OwnedThread(Some(thread::spawn(move || {
        wake.bind_current().unwrap();
        ready_tx.send(()).unwrap();
        let deadline = Instant::now() + Duration::from_secs(2);
        loop {
            if let Ok(item) = receiver.try_recv() {
                done_tx.send(item).unwrap();
                return true;
            }
            let Some(left) = deadline.checked_duration_since(Instant::now()) else {
                return false;
            };
            wake.wait_for(left).unwrap();
        }
    })));
    ready_rx.recv_timeout(Duration::from_secs(1)).unwrap();
    // Readiness is established outside the final-check/park interval. The long
    // fallback cannot itself satisfy the parent's earlier completion deadline.
    thread::sleep(Duration::from_millis(20));
    let admitted = sender.try_send(73_u64);
    let observed = done_rx.recv_timeout(Duration::from_secs(1));
    let joined = worker.join().unwrap();
    assert_eq!(admitted, Ok(()));
    assert_eq!(observed, Ok(73));
    assert!(
        joined,
        "native worker exhausted its absolute fallback deadline"
    );
}

#[test]
#[ignore = "bounded held-owner notification witness; run alone"]
fn producer_notification_does_not_wait_for_held_bound_owner() {
    let wake = Arc::new(OwnerWake::default());
    let released = Arc::new(AtomicBool::new(false));
    let (ready_tx, ready_rx) = mpsc::sync_channel(1);
    let (resume_tx, resume_rx) = mpsc::sync_channel(1);
    let owner = wake.clone();
    let owner_released = released.clone();
    let worker = OwnedThread(Some(thread::spawn(move || {
        owner.bind_current().unwrap();
        ready_tx.send(()).unwrap();
        let resumed = resume_rx.recv_timeout(Duration::from_secs(2)).is_ok();
        owner_released.store(true, Ordering::Release);
        resumed
    })));
    ready_rx.recv_timeout(Duration::from_secs(1)).unwrap();
    let began = Instant::now();
    let ((), calls) = count_local_handoff_allocations(|| {
        for _ in 0..10_000 {
            wake.notify();
        }
    });
    let elapsed = began.elapsed();
    let still_held = !released.load(Ordering::Acquire);
    let resumed = resume_tx.send(());
    let joined = worker.join().unwrap();
    assert!(still_held, "producer notification awaited owner progress");
    assert!(elapsed < Duration::from_secs(1));
    assert_eq!(
        calls, 0,
        "cross-thread bound notification allocated Rust memory"
    );
    assert!(resumed.is_ok() && joined);
    assert!(wake.take_pending());
}

#[test]
#[ignore = "release-only bound-target F3 admission cost; run alone"]
fn bound_f3_mapper_and_preserving_admission_keep_original_cost_budgets() {
    assert!(!cfg!(debug_assertions));
    let mut fixture = ObservationPipeline::top_position_owner_load_fixture();
    let settings = fixture.settings.clone();
    let (ingress, mut receiver) = ObservationIngress::bounded(settings.clone());
    let consumer = ingress.clone();
    let (ready_tx, ready_rx) = mpsc::sync_channel(1);
    let (finished_tx, finished_rx) = mpsc::sync_channel(1);
    let (item_tx, item_rx) = mpsc::sync_channel(1);
    let worker = OwnedThread(Some(thread::spawn(move || {
        receiver.bind_owner().unwrap();
        for _ in 0..650 {
            // The previous admission-finished token was already observed.
            // No producer or close can notify before this readiness signal.
            receiver.wait_idle().unwrap();
            ready_tx.send(()).unwrap();
            let deadline = Instant::now() + Duration::from_secs(2);
            let item = loop {
                if let Some(item) = receiver.try_next() {
                    break item;
                }
                assert!(Instant::now() < deadline, "bound owner receive deadline");
                receiver.wait_idle().unwrap();
            };
            item_tx.send(item).unwrap();
            // Receiving data can precede notify's return. Wait for that return
            // before clearing the next hint; readiness alone is insufficient.
            finished_rx.recv_timeout(Duration::from_secs(2)).unwrap();
        }
        let deadline = Instant::now() + Duration::from_secs(2);
        while !consumer.publishers_finished() {
            assert!(Instant::now() < deadline, "bound owner close deadline");
            receiver.wait_idle().unwrap();
        }
        assert!(receiver.try_next().is_none());
        650
    })));
    let (mut cpu, mut wall) = ([0_u32; 650], [0_u32; 650]);
    for index in 0..650 {
        ready_rx.recv_timeout(Duration::from_secs(2)).unwrap();
        let value = fixture.prepare(4.0 + f64::from(u8::try_from(index % 2).unwrap()));
        let began = Instant::now();
        let cpu_started = handoff_cpu_started();
        let (admitted, calls) = count_local_handoff_allocations(|| {
            let item = direct_work_item(value, &settings).unwrap();
            ingress.try_publish_top_position(item)
        });
        cpu[index] = narrow_latency(u128::from(handoff_cpu_elapsed_us(cpu_started)));
        wall[index] = narrow_latency(began.elapsed().as_micros());
        // All test coordination follows the complete timed production call.
        finished_tx.send(()).unwrap();
        admitted.unwrap();
        assert_eq!(calls, 0, "bound F3 mapper plus admission allocated");
        let actual = item_rx.recv_timeout(Duration::from_secs(2)).unwrap();
        assert!(Arc::ptr_eq(&settings, &actual.settings));
        assert_eq!(actual.observation.header, value.header);
        assert_eq!(actual.observation.payload, value.payload);
    }
    ingress.close();
    assert_eq!(worker.join().unwrap(), 650);
    fixture.close();
    cpu.sort_unstable();
    wall.sort_unstable();
    let cpu_values = (percentile(&cpu, 95), percentile(&cpu, 99), cpu[649]);
    let wall_values = (percentile(&wall, 95), percentile(&wall, 99), wall[649]);
    println!(
        "BOUND_F3_ADMISSION=count=650;bound_target=true;fresh_hint_each_sample=true;allocations=0;cpu_p95_us={};cpu_p99_us={};cpu_max_us={};wall_p95_us={};wall_p99_us={};wall_max_us={};actual_join=true;recording=false",
        cpu_values.0, cpu_values.1, cpu_values.2, wall_values.0, wall_values.1, wall_values.2
    );
    assert!(cpu_values.0 < 50 && cpu_values.1 < 50 && cpu_values.2 < 250);
    assert!(wall_values.1 < 50);
}
