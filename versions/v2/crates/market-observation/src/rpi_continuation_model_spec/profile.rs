//! Isolated model profile: not a production exporter or end-to-end CPU gate.
use super::{ring::Ring, *};
use std::{
    sync::mpsc::{self, SyncSender, TrySendError},
    thread,
};

const FRAME_ENTRIES: usize = 512;
const PREFIX: usize = 2_048;

struct Frame {
    offset: usize,
    len: usize,
    words: Box<[Words; FRAME_ENTRIES]>,
}

fn words(ordinal: u64) -> Words {
    [ordinal, ordinal ^ 0x55aa, (-0.0_f64).to_bits(), ordinal % 3]
}

fn send_frame(cursor: &Cursor, sender: &SyncSender<Frame>, frame: Frame) -> Result<(), ReadError> {
    send_frame_observed(cursor, sender, frame, || {})
}

fn send_frame_observed(
    cursor: &Cursor,
    sender: &SyncSender<Frame>,
    mut frame: Frame,
    mut observe_full: impl FnMut(),
) -> Result<(), ReadError> {
    // Reuse the exact owned frame returned by a full mailbox. No retry
    // allocation and no page handle survives this handoff.
    loop {
        cursor.validate()?;
        match sender.try_send(frame) {
            Ok(()) => return Ok(()),
            Err(TrySendError::Full(returned)) => {
                frame = returned;
                observe_full();
            }
            Err(TrySendError::Disconnected(_)) => return Err(ReadError::Cancelled),
        }
        // Only copied frame data survives this wait. Cancellation/deadline is
        // observed independently of market input and without holding a page.
        thread::sleep(Duration::from_millis(1));
    }
}

struct Workers {
    stop: Arc<AtomicBool>,
    writer: Option<thread::JoinHandle<()>>,
    sink: Option<thread::JoinHandle<(usize, u64)>>,
}

impl Drop for Workers {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(writer) = self.writer.take() {
            let _ = writer.join();
        }
        if let Some(sink) = self.sink.take() {
            let _ = sink.join();
        }
    }
}

pub(super) fn healthy_profile(rate_per_ms: usize) {
    let mut ring = Ring::new(MAX_PROFILE, rate_per_ms as u64);
    for ordinal in 1..=MAX_PROFILE as u64 {
        ring.push(words(ordinal));
    }
    let capture_started = Instant::now();
    let scalar_bits = [
        0.0_f64.to_bits(),
        1.0_f64.to_bits(),
        MAX_PROFILE as u64,
        987,
        0,
        0,
        0,
        7,
    ];
    let cursor = ring
        .snapshot(MAX_PROFILE as u64, scalar_bits, Duration::from_secs(2))
        .unwrap();
    let prefix_started = Instant::now();
    let prefix: Box<[Words]> = (0..PREFIX)
        .map(|index| cursor.read(index).unwrap())
        .collect();
    let prefix_us = prefix_started.elapsed().as_micros();
    let stop = Arc::new(AtomicBool::new(false));
    let writer_stop = stop.clone();
    let progress = Arc::new(AtomicUsize::new(0));
    let writer_progress = progress.clone();
    // Overdrive the scheduler slightly so millisecond batch quantization
    // cannot turn nominal20k/40k into a weaker actual-rate claim.
    let writer_batch = rate_per_ms * 11 / 10;
    let (ready, wait_ready) = mpsc::sync_channel(1);
    let writer = thread::spawn(move || {
        let started = Instant::now();
        let mut batch = 0_u32;
        while !writer_stop.load(Ordering::SeqCst) {
            for _ in 0..writer_batch {
                let next = ring.next_ordinal;
                ring.push(words(next));
                writer_progress.fetch_add(1, Ordering::SeqCst);
            }
            if batch == 0 {
                let _ = ready.try_send(());
            }
            batch += 1;
            let due = started + Duration::from_millis(u64::from(batch));
            if let Some(delay) = due.checked_duration_since(Instant::now()) {
                thread::sleep(delay);
            }
        }
    });
    // Own the running writer BEFORE any fallible sink/channel setup.
    let mut workers = Workers {
        stop,
        writer: Some(writer),
        sink: None,
    };
    let (sender, receiver) = mpsc::sync_channel::<Frame>(2);
    let sink_stop = workers.stop.clone();
    let sink = thread::spawn(move || {
        let mut count = 0;
        let mut checksum = 0_u64;
        loop {
            match receiver.recv_timeout(Duration::from_millis(10)) {
                Ok(frame) => {
                    assert_eq!(frame.offset, count);
                    for value in &frame.words[..frame.len] {
                        assert_eq!(
                            *value,
                            words(count as u64 + 1),
                            "export silently skipped or mixed its original fenced range"
                        );
                        checksum = checksum.wrapping_add(value[0]);
                        count += 1;
                    }
                }
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
                Err(mpsc::RecvTimeoutError::Timeout) if sink_stop.load(Ordering::SeqCst) => break,
                Err(mpsc::RecvTimeoutError::Timeout) => {}
            }
        }
        (count, checksum)
    });
    workers.sink = Some(sink);
    wait_ready.recv_timeout(Duration::from_secs(2)).unwrap();
    let progress_before = progress.load(Ordering::SeqCst);
    let started = Instant::now();
    for offset in (0..cursor.len).step_by(FRAME_ENTRIES) {
        let mut frame = Frame {
            offset,
            len: FRAME_ENTRIES.min(cursor.len - offset),
            words: Box::new([[0; 4]; FRAME_ENTRIES]),
        };
        for index in 0..frame.len {
            let absolute = offset + index;
            frame.words[index] = if absolute < PREFIX {
                prefix[absolute]
            } else {
                cursor.read(absolute).unwrap()
            };
        }
        send_frame(&cursor, &sender, frame).unwrap();
    }
    drop(sender);
    let (count, checksum) = workers.sink.take().unwrap().join().unwrap();
    let elapsed_us = started.elapsed().as_micros();
    let capture_to_sink_us = capture_started.elapsed().as_micros();
    let actual_appends = progress.load(Ordering::SeqCst) - progress_before;
    workers.stop.store(true, Ordering::SeqCst);
    workers.writer.take().unwrap().join().unwrap();
    assert!(
        actual_appends > 0,
        "writer did not actually progress during export"
    );
    let observed_rate = actual_appends as u128 * 1_000_000 / elapsed_us.max(1);
    assert!(
        observed_rate >= (rate_per_ms * 1_000) as u128,
        "writer missed the declared model load: observed={observed_rate}/s target={}/s",
        rate_per_ms * 1_000
    );
    assert_eq!(count, MAX_PROFILE);
    assert_eq!(
        checksum,
        (MAX_PROFILE as u64) * (MAX_PROFILE as u64 + 1) / 2
    );
    assert_eq!(cursor.fence, MAX_PROFILE as u64);
    assert_eq!(cursor.scalar_bits, scalar_bits);
    let page_count = MAX_PROFILE.div_ceil(PAGE_SLOTS);
    let page_metadata =
        page_count * (std::mem::size_of::<Page>() + 4 * std::mem::size_of::<usize>());
    let slot_box = std::mem::size_of::<[Slot; PAGE_SLOTS]>();
    let prefix_bytes = PREFIX * std::mem::size_of::<Words>();
    // Two queued, one being filled, one at the sink; no hidden full export Vec.
    let frame_bytes = 4 * std::mem::size_of::<[Words; FRAME_ENTRIES]>();
    let extra = page_metadata + prefix_bytes + frame_bytes + slot_box + 1_024;
    let retired_weak =
        page_count * (std::mem::size_of::<Page>() + 3 * std::mem::size_of::<usize>());
    assert_eq!(std::mem::size_of::<Slot>(), 40);
    assert!(extra <= 256 * 1024);
    assert!(extra + retired_weak <= 512 * 1024);
    println!(
        "CONTINUATION_MODEL=capacity={MAX_PROFILE};scheduled_appends_per_s={};required_appends_per_s={};observed_appends_per_s={observed_rate};actual_appends_during_export={actual_appends};prefix_entries={PREFIX};prefix_wall_us={prefix_us};export_wall_us={elapsed_us};capture_to_sink_wall_us={capture_to_sink_us};exported={count};checksum={checksum};slot_bytes=40;extra_layout_charge_bytes={extra};with_retired_weak_directory_bytes={};production_exporter=false;allocator_or_rss_proof=false",
        writer_batch * 1000,
        rate_per_ms * 1000,
        extra + retired_weak
    );
}

#[test]
fn writer_is_joined_when_later_fixture_setup_unwinds() {
    let stop = Arc::new(AtomicBool::new(false));
    let stopped = Arc::new(AtomicBool::new(false));
    let writer_stop = stop.clone();
    let writer_stopped = stopped.clone();
    let interrupted = std::panic::catch_unwind(|| {
        let writer = thread::spawn(move || {
            while !writer_stop.load(Ordering::SeqCst) {
                thread::yield_now();
            }
            writer_stopped.store(true, Ordering::SeqCst);
        });
        let _workers = Workers {
            stop,
            writer: Some(writer),
            sink: None,
        };
        panic!("controlled failure after writer spawn before sink setup");
    });
    assert!(interrupted.is_err());
    assert!(stopped.load(Ordering::SeqCst));
}

#[test]
#[ignore = "isolated release-only maximum-state continuation MODEL profile, not production approval"]
fn maximum_profile_exports_its_original_fence_during_20k_and_40k_writer_progress() {
    super::run_profile_for_allocator_test(20, false);
    super::run_profile_for_allocator_test(40, true);
}

#[test]
fn blocked_sink_expires_without_new_inputs_or_retained_strong_page_ownership() {
    let mut ring = Ring::new(2_048, 1);
    for ordinal in 1..=2_048 {
        ring.push(words(ordinal));
    }
    let released = ring.released_bytes.clone();
    let cursor = ring
        .snapshot(2_048, [0; 8], Duration::from_millis(250))
        .unwrap();
    let cancellation = cursor.clone();
    let (sender, _unread_sink) = mpsc::sync_channel(2);
    let (result, wait_result) = mpsc::channel();
    let full = Arc::new(AtomicBool::new(false));
    let producer_full = full.clone();
    let producer = thread::spawn(move || {
        let outcome = (0..4).try_for_each(|offset| {
            let mut frame = Frame {
                offset: offset * FRAME_ENTRIES,
                len: FRAME_ENTRIES,
                words: Box::new([[0; 4]; FRAME_ENTRIES]),
            };
            for index in 0..frame.len {
                frame.words[index] = cursor.read(offset * FRAME_ENTRIES + index)?;
            }
            send_frame_observed(&cursor, &sender, frame, || {
                producer_full.store(true, Ordering::SeqCst);
            })
        });
        let _ = result.send(outcome);
    });
    let observed = wait_result.recv_timeout(Duration::from_secs(2));
    cancellation.cancel();
    producer.join().unwrap();
    assert!(
        full.load(Ordering::SeqCst),
        "fixture never reached actual blocked-sink admission"
    );
    assert_eq!(observed.unwrap(), Err(ReadError::Expired));
    // Queued frames and both cursor directories remain alive. Only copied
    // words can be retained there; every original slot Box must still free.
    drop(ring);
    assert_eq!(
        released.load(Ordering::SeqCst),
        2_048 * std::mem::size_of::<Slot>()
    );
}
