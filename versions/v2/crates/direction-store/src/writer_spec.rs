//! The writer keeps what was published and never holds the publisher up.
use std::sync::atomic::Ordering;
use std::sync::mpsc::{Receiver, SyncSender, sync_channel};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use v2_direction_host::{DecisionInput, LogRecord, Measurement, measure};
use v2_operation_settings::OperationCandidate;
use v2_runtime_core::{BookLevel, BookValidity, EvidenceSnapshot, MarketStateSnapshot};

use crate::{LogSink, StoreError, spawn};

const T0: u64 = 1_796_774_400_000_000;

/// The record of second `second` over a valid two-sided book.
fn measurement(second: u64) -> Measurement {
    let settings = OperationCandidate::parse("direction.mode = measure")
        .unwrap()
        .accept(1)
        .unwrap();
    let level = |price, quantity| BookLevel { price, quantity };
    let at_us = T0 + second * 1_000_000;
    let market = MarketStateSnapshot {
        symbol: "BTCUSDT".into(),
        validity: BookValidity::Valid,
        last_exchange_time_us: at_us,
        last_receive_time_us: at_us,
        bids: vec![level(99.98, 2.0)].into(),
        asks: vec![level(100.02, 3.0)].into(),
        ..MarketStateSnapshot::default()
    };
    let evidence = EvidenceSnapshot::unavailable();
    measure(
        &DecisionInput::freeze(&market, &evidence, at_us, &settings),
        &settings,
    )
    .unwrap()
}

/// A store in memory that takes `delay` per record and refuses every
/// record whose second is a multiple of `refuse_every`.
#[derive(Clone, Default)]
struct Kept {
    records: Arc<Mutex<Vec<LogRecord>>>,
    delay: Duration,
    refuse_every: u64,
}

impl LogSink for Kept {
    fn append(&mut self, record: &LogRecord) -> Result<(), StoreError> {
        thread::sleep(self.delay);
        let second = (record.instant_us - T0) / 1_000_000;
        if self.refuse_every > 0 && second % self.refuse_every == 0 {
            return Err(StoreError::Database("refused".into()));
        }
        self.records.lock().unwrap().push(record.clone());
        Ok(())
    }
}

/// Publishes `count` records the way the owner does: without waiting.
/// Returns how many did not fit and the longest single publication.
fn publish(publisher: &SyncSender<Measurement>, count: u64) -> (u64, Duration) {
    let (mut dropped, mut slowest) = (0, Duration::ZERO);
    for second in 0..count {
        let record = measurement(second);
        let started = Instant::now();
        dropped += u64::from(publisher.try_send(record).is_err());
        slowest = slowest.max(started.elapsed());
    }
    (dropped, slowest)
}

fn channel(capacity: usize) -> (SyncSender<Measurement>, Receiver<Measurement>) {
    sync_channel(capacity)
}

#[test]
fn records_written_are_records_published_minus_the_counted_drops() {
    let (publisher, records) = channel(4);
    let kept = Kept {
        delay: Duration::from_millis(5),
        ..Kept::default()
    };
    let writer = spawn(records, kept.clone()).unwrap();
    let (dropped, _) = publish(&publisher, 40);
    drop(publisher);
    let counters = writer.join();
    let written = counters.written.load(Ordering::Acquire);
    assert!(dropped > 0, "a store of 5 ms per record cannot keep up");
    assert_eq!(written, 40 - dropped);
    assert_eq!(counters.failed.load(Ordering::Acquire), 0);
    // What was kept is exactly what was taken, in order, in plain form.
    let kept = kept.records.lock().unwrap();
    assert_eq!(kept.len() as u64, written);
    assert!(
        kept.windows(2)
            .all(|pair| pair[0].instant_us < pair[1].instant_us)
    );
    assert_eq!(kept[0], measurement(0).log());
}

#[test]
fn a_slow_or_failing_store_never_delays_the_publisher() {
    let (publisher, records) = channel(4);
    // A quarter of a second per record, and one record in three refused.
    let kept = Kept {
        delay: Duration::from_millis(250),
        refuse_every: 3,
        ..Kept::default()
    };
    let writer = spawn(records, kept.clone()).unwrap();
    let started = Instant::now();
    let (dropped, slowest) = publish(&publisher, 30);
    let elapsed = started.elapsed();
    // Thirty publications against a store that would need 7.5 s for them.
    assert!(elapsed < Duration::from_millis(200), "{elapsed:?}");
    assert!(slowest < Duration::from_millis(50), "{slowest:?}");
    assert!(dropped >= 24);
    drop(publisher);
    let counters = writer.join();
    let (written, failed) = (
        counters.written.load(Ordering::Acquire),
        counters.failed.load(Ordering::Acquire),
    );
    // Every record is accounted for: kept, refused by the store or dropped.
    assert_eq!(written + failed + dropped, 30);
    assert!(failed >= 1, "second 0 is always taken and always refused");
    assert_eq!(kept.records.lock().unwrap().len() as u64, written);
}
