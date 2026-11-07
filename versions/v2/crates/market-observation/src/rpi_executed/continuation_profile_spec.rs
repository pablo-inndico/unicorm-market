use super::*;
use crate::{RpiExecutedTrade, RpiReducerOutcome};
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering},
        mpsc::{self, SyncSender, TrySendError},
    },
    thread,
};
use v2_runtime_core::{SettingsCandidate, SettingsPort};

const FRAME: usize = 512;
type Words = [u64; 4];
struct Frame {
    offset: usize,
    len: usize,
    words: Box<[Words; FRAME]>,
}

fn words(n: u64) -> Words {
    [n, 1.0f64.to_bits(), 0.5f64.to_bits(), 0]
}
fn sample(n: u64) -> RpiExecutedTrade {
    RpiExecutedTrade {
        sequence: n,
        receive_time_us: n,
        total_quantity: 1.0,
        non_rpi_quantity: Some(0.5),
    }
}
fn setup() -> (SharedSettingsSnapshot, RpiExecutedReducer) {
    let s = SettingsPort::new()
        .apply(SettingsCandidate::minimal("BTCUSDT"))
        .unwrap();
    let r = RpiExecutedReducer::new(
        s.candidate().operation_profile().policy.fast_window_us,
        s.candidate().observation_policy.high_rate_queue_capacity * 32,
    )
    .unwrap();
    (s, r)
}
fn send(
    c: &RpiContinuationCursor,
    tx: &SyncSender<Frame>,
    mut frame: Frame,
    mut full: impl FnMut(),
) -> Result<(), RpiContinuationError> {
    loop {
        c.validate()?;
        match tx.try_send(frame) {
            Ok(()) => return Ok(()),
            Err(TrySendError::Full(value)) => {
                frame = value;
                full();
            }
            Err(TrySendError::Disconnected(_)) => return Err(RpiContinuationError::Cancelled),
        }
        thread::sleep(Duration::from_micros(1000));
    }
}
struct Workers {
    stop: Arc<AtomicBool>,
    writer: Option<thread::JoinHandle<RpiExecutedReducer>>,
    sink: Option<thread::JoinHandle<(usize, u64)>>,
}
impl Drop for Workers {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(w) = self.writer.take() {
            let _ = w.join();
        }
        if let Some(s) = self.sink.take() {
            let _ = s.join();
        }
    }
}

#[test]
#[ignore = "isolated release-only ACTUAL RPI reducer/export profile, not runtime custody/allocator proof"]
fn maximum_actual_rpi_state_stream_preserves_original_rows_during_20k_and_40k_apply() {
    assert!(!cfg!(debug_assertions), "run this profile with --release");
    for required in [20usize, 40] {
        healthy(required);
    }
}
fn healthy(required: usize) {
    let (s, mut reducer) = setup();
    let capacity = backing::MAX_PROFILE;
    for n in 1..=capacity as u64 {
        assert_eq!(reducer.apply(sample(n)), RpiReducerOutcome::Applied);
    }
    let capture_started = Instant::now();
    let cursor = reducer.begin_continuation(&s, capacity as u64 + 1).unwrap();
    let header = *cursor.header();
    let prefix_started = Instant::now();
    let prefix: Box<[Words]> = (0..2048)
        .map(|i| Contribution::from(cursor.read(i).unwrap()).words())
        .collect();
    let prefix_us = prefix_started.elapsed().as_micros();
    let stop = Arc::new(AtomicBool::new(false));
    let writer_stop = stop.clone();
    let progress = Arc::new(AtomicUsize::new(0));
    let writer_progress = progress.clone();
    let (ready, wait_ready) = mpsc::sync_channel(1);
    let scheduled = required * 11 / 10;
    let writer = thread::spawn(move || {
        let started = Instant::now();
        let mut tick = 0u64;
        let mut n = capacity as u64;
        while !writer_stop.load(Ordering::SeqCst) {
            for _ in 0..scheduled {
                n += 1;
                assert_eq!(reducer.apply(sample(n)), RpiReducerOutcome::Applied);
                writer_progress.fetch_add(1, Ordering::SeqCst);
            }
            if tick == 0 {
                let _ = ready.try_send(());
            }
            tick += 1;
            if let Some(delay) = (started + Duration::from_micros(tick * 1000))
                .checked_duration_since(Instant::now())
            {
                thread::sleep(delay);
            }
        }
        reducer
    });
    // Own a running writer before any subsequent fallible fixture operation.
    let mut workers = Workers {
        stop,
        writer: Some(writer),
        sink: None,
    };
    let (sender, receiver) = mpsc::sync_channel::<Frame>(2);
    let sink_stop = workers.stop.clone();
    workers.sink = Some(thread::spawn(move || {
        let mut count = 0;
        let mut checksum = 0u64;
        loop {
            match receiver.recv_timeout(Duration::from_micros(10_000)) {
                Ok(frame) => {
                    assert_eq!(frame.offset, count);
                    for row in &frame.words[..frame.len] {
                        assert_eq!(
                            *row,
                            words(count as u64 + 1),
                            "actual export changed its original range/raw bits"
                        );
                        checksum = checksum.checked_add(row[0]).unwrap();
                        count += 1;
                    }
                }
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
                Err(mpsc::RecvTimeoutError::Timeout) if sink_stop.load(Ordering::SeqCst) => break,
                Err(mpsc::RecvTimeoutError::Timeout) => {}
            }
        }
        (count, checksum)
    }));
    wait_ready
        .recv_timeout(Duration::from_micros(2_000_000))
        .unwrap();
    let before = progress.load(Ordering::SeqCst);
    let started = Instant::now();
    for offset in (0..capacity).step_by(FRAME) {
        let mut frame = Frame {
            offset,
            len: FRAME.min(capacity - offset),
            words: Box::new([[0; 4]; FRAME]),
        };
        for i in 0..frame.len {
            let index = offset + i;
            frame.words[i] = if index < prefix.len() {
                prefix[index]
            } else {
                Contribution::from(cursor.read(index).unwrap()).words()
            };
        }
        send(&cursor, &sender, frame, || {}).unwrap();
    }
    drop(sender);
    let (count, checksum) = workers.sink.take().unwrap().join().unwrap();
    cursor.validate().unwrap(); // Control-only terminal check after actual sink completion.
    let elapsed = started.elapsed().as_micros();
    let total_us = capture_started.elapsed().as_micros();
    let appends = progress.load(Ordering::SeqCst) - before;
    workers.stop.store(true, Ordering::SeqCst);
    let live = workers.writer.take().unwrap().join().unwrap();
    let achieved = appends as u128 * 1_000_000 / elapsed.max(1);
    assert!(
        appends > 0 && achieved >= (required * 1000) as u128,
        "actual apply missed required rate: {achieved}"
    );
    assert_eq!(count, capacity);
    assert_eq!(checksum, capacity as u64 * (capacity as u64 + 1) / 2);
    assert_eq!(*cursor.header(), header);
    assert!(live.last_sequence.unwrap() > header.last_sequence.unwrap());
    assert_eq!(std::mem::size_of::<Words>() * FRAME, 16_384);
    // Known structural payload/metadata charge ONLY, not allocator/channel/RSS evidence.
    let known_extra = backing::ContributionRing::known_storage_overhead(capacity)
        + std::mem::size_of::<RpiContinuationCursor>()
        + 2 * std::mem::size_of::<usize>()
        + std::mem::size_of::<AtomicBool>()
        + 4 * std::mem::size_of::<Frame>()
        + 2048 * std::mem::size_of::<Words>()
        + 4 * std::mem::size_of::<[Words; FRAME]>()
        + 128 * 40;
    assert!(known_extra <= 256 * 1024);
    println!(
        "ACTUAL_RPI_EXPORT=capacity={capacity};scheduled_per_s={};required_per_s={};achieved_per_s={achieved};appends={appends};prefix_us={prefix_us};stream_us={elapsed};capture_to_sink_us={total_us};rows={count};checksum={checksum};known_structural_extra_bytes={known_extra};allocator_channel_stacks_rss_included=false;runtime_custody_fairness_proof=false",
        scheduled * 1000,
        required * 1000
    );
}

#[test]
fn actual_blocked_sink_cancels_without_new_inputs_or_page_retention() {
    let (s, mut reducer) = setup();
    for n in 1..=2048 {
        reducer.apply(sample(n));
    }
    let cursor = reducer.begin_continuation(&s, 2049).unwrap();
    let cancel = cursor.clone();
    let (sender, _unread) = mpsc::sync_channel(2);
    let (full, wait_full) = mpsc::sync_channel(1);
    let (outcome, result) = mpsc::channel();
    let producer = thread::spawn(move || {
        let result = (0..4).try_for_each(|n| {
            let mut frame = Frame {
                offset: n * FRAME,
                len: FRAME,
                words: Box::new([[0; 4]; FRAME]),
            };
            for i in 0..FRAME {
                frame.words[i] = Contribution::from(cursor.read(frame.offset + i)?).words();
            }
            send(&cursor, &sender, frame, || {
                let _ = full.try_send(());
            })
        });
        let _ = outcome.send(result);
    });
    let observed_full = wait_full.recv_timeout(Duration::from_micros(2_000_000));
    cancel.cancel();
    let observed = result.recv_timeout(Duration::from_micros(2_000_000));
    producer.join().unwrap();
    assert!(observed_full.is_ok());
    assert_eq!(observed.unwrap(), Err(RpiContinuationError::Cancelled));
    drop(reducer);
    assert_eq!(cancel.validate(), Err(RpiContinuationError::Cancelled));
}
#[test]
fn rows_are_copied_values_without_page_ownership() {
    fn copy<T: Copy>() {}
    copy::<RpiContinuationRow>();
    assert!(!std::mem::needs_drop::<RpiContinuationRow>());
}
