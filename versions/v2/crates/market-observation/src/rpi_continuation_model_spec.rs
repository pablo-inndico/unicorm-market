//! TEST-ONLY concurrency/storage model; no production reducer imports this.
use std::{
    sync::{
        Arc, Weak,
        atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering},
    },
    time::{Duration, Instant},
};

#[path = "rpi_continuation_model_spec/profile.rs"]
mod profile;
#[path = "rpi_continuation_model_spec/ring.rs"]
mod ring;
#[path = "rpi_continuation_model_spec/tests.rs"]
mod tests;

const PAGE_SLOTS: usize = 128;
const MAX_ORDINAL: u64 = u64::MAX >> 1;
const MAX_PROFILE: usize = 262_144;

type Words = [u64; 4];

struct Slot {
    tag: AtomicU64,
    payload: [AtomicU64; 4],
}

impl Slot {
    fn new() -> Self {
        Self {
            tag: AtomicU64::new(0),
            payload: std::array::from_fn(|_| AtomicU64::new(0)),
        }
    }

    fn write(&self, ordinal: u64, words: Words) {
        self.tag.store(ordinal << 1, Ordering::SeqCst);
        for (target, word) in self.payload.iter().zip(words) {
            target.store(word, Ordering::SeqCst);
        }
        self.tag.store((ordinal << 1) | 1, Ordering::SeqCst);
    }

    fn read(&self, ordinal: u64) -> Option<Words> {
        self.read_observed(ordinal, |_| {})
    }

    fn read_observed(&self, ordinal: u64, mut observe: impl FnMut(usize)) -> Option<Words> {
        if self.tag.load(Ordering::SeqCst) != ((ordinal << 1) | 1) {
            return None;
        }
        observe(0);
        let mut words = [0; 4];
        for (index, word) in words.iter_mut().enumerate() {
            *word = self.payload[index].load(Ordering::SeqCst);
            observe(index + 1);
        }
        (self.tag.load(Ordering::SeqCst) == ((ordinal << 1) | 1)).then_some(words)
    }

    // Only the single live writer uses this accessor, never a cursor.
    fn writer_words(&self) -> Words {
        std::array::from_fn(|index| self.payload[index].load(Ordering::SeqCst))
    }
}

struct Page {
    slots: Option<Box<[Slot; PAGE_SLOTS]>>,
    released_bytes: Arc<AtomicUsize>,
}

impl Page {
    fn slot(&self, index: usize) -> &Slot {
        &self.slots.as_ref().unwrap()[index]
    }
}

impl Drop for Page {
    fn drop(&mut self) {
        drop(self.slots.take());
        // Release evidence follows actual boxed payload destruction, not a
        // strong/weak count observation before a destructor has completed.
        self.released_bytes
            .fetch_add(std::mem::size_of::<[Slot; PAGE_SLOTS]>(), Ordering::SeqCst);
    }
}

struct Control {
    alive: AtomicBool,
    valid: AtomicBool,
    reset: AtomicU64,
    instance: u64,
}
struct Directory {
    pages: Box<[Weak<Page>]>,
    control: Arc<Control>,
    capacity: usize,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum ReadError {
    Cancelled,
    Expired,
    Reset,
    Exhausted,
    OwnerGone,
    Overwritten,
    OutOfRange,
}

#[derive(Clone)]
struct Cursor {
    directory: Arc<Directory>,
    instance: u64,
    reset: u64,
    head: usize,
    len: usize,
    first_ordinal: u64,
    fence: u64,
    scalar_bits: [u64; 8],
    cancelled: Arc<AtomicBool>,
    expires: Instant,
}

/// Test-harness forwarding only. An including allocator test can measure the
/// SAME model rather than a second implementation or a production API.
pub(super) fn run_profile_for_allocator_test(rate_per_ms: usize, replacement: bool) {
    if replacement {
        let mut retired = ring::Ring::new(MAX_PROFILE, 999);
        for ordinal in 1..=MAX_PROFILE as u64 {
            retired.push([ordinal; 4]);
        }
        let old_cursor = retired.snapshot(1, [0; 8], Duration::from_secs(5)).unwrap();
        let held_page = old_cursor.directory.pages[0].upgrade().unwrap();
        let released = retired.released_bytes.clone();
        drop(retired);
        assert_eq!(
            released.load(Ordering::SeqCst),
            (MAX_PROFILE - PAGE_SLOTS) * std::mem::size_of::<Slot>()
        );
        profile::healthy_profile(rate_per_ms);
        assert_eq!(old_cursor.read(0), Err(ReadError::OwnerGone));
        drop(held_page);
        assert_eq!(
            released.load(Ordering::SeqCst),
            MAX_PROFILE * std::mem::size_of::<Slot>()
        );
        drop(old_cursor);
    } else {
        profile::healthy_profile(rate_per_ms);
    }
}

impl Cursor {
    fn validate(&self) -> Result<(), ReadError> {
        let control = &self.directory.control;
        if self.cancelled.load(Ordering::SeqCst) {
            return Err(ReadError::Cancelled);
        }
        if Instant::now() >= self.expires {
            return Err(ReadError::Expired);
        }
        if !control.alive.load(Ordering::SeqCst) {
            return Err(ReadError::OwnerGone);
        }
        if !control.valid.load(Ordering::SeqCst) {
            return Err(ReadError::Exhausted);
        }
        if control.instance != self.instance || control.reset.load(Ordering::SeqCst) != self.reset {
            return Err(ReadError::Reset);
        }
        Ok(())
    }

    fn read(&self, offset: usize) -> Result<Words, ReadError> {
        self.validate()?;
        if offset >= self.len {
            return Err(ReadError::OutOfRange);
        }
        let physical = (self.head + offset) % self.directory.capacity;
        let ordinal = self
            .first_ordinal
            .checked_add(offset as u64)
            .filter(|value| *value <= MAX_ORDINAL)
            .ok_or(ReadError::Exhausted)?;
        let page = self.directory.pages[physical / PAGE_SLOTS]
            .upgrade()
            .ok_or(ReadError::OwnerGone)?;
        let words = page.slot(physical % PAGE_SLOTS).read(ordinal);
        drop(page); // no strong page survives into a returned frame or yield
        self.validate()?;
        words.ok_or(ReadError::Overwritten)
    }

    fn cancel(&self) {
        self.cancelled.store(true, Ordering::SeqCst);
    }
}

#[test]
fn bounded_slot_read_refuses_overwrite_at_every_payload_boundary() {
    for phase in 0..=4 {
        let slot = Slot::new();
        slot.write(1, [11, 22, 33, 44]);
        assert_eq!(slot.read(1), Some([11, 22, 33, 44]));
        let result = slot.read_observed(1, |point| {
            if point == phase {
                slot.write(2, [55, 66, 77, 88]);
            }
        });
        assert_eq!(result, None, "overwrite accepted at read boundary{phase}");
        assert_eq!(slot.read(1), None);
        assert_eq!(slot.read(2), Some([55, 66, 77, 88]));
    }
}
