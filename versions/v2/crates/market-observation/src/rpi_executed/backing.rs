use super::Contribution;
use std::sync::{
    Arc,
    atomic::{AtomicBool, AtomicU64, Ordering},
};
use std::time::Instant;
mod cursor;
mod slot;
pub(super) use cursor::{Cursor, ReadError};
use slot::{PAGE_SLOTS, Page, Slot, Words};
const MAX_ORDINAL: u64 = u64::MAX >> 1;
pub(super) const MAX_PROFILE: usize = 262_144;

#[derive(Debug)]
struct Control {
    alive: AtomicBool,
    valid: AtomicBool,
    reset: AtomicU64,
}
#[derive(Debug)]
struct Directory {
    pages: Box<[std::sync::Weak<Page>]>,
    control: Control,
    capacity: usize,
}

#[derive(Debug)]
pub(super) struct ContributionRing {
    pages: Box<[Arc<Page>]>,
    directory: Arc<Directory>,
    head: usize,
    tail: usize,
    len: usize,
    next_ordinal: u64,
}
impl ContributionRing {
    pub(super) fn new(capacity: usize) -> Self {
        Self::with_pages(capacity, Page::new)
    }
    fn with_pages(capacity: usize, mut create: impl FnMut() -> Page) -> Self {
        assert!(capacity > 0);
        let pages: Box<[_]> = (0..capacity.div_ceil(PAGE_SLOTS))
            .map(|_| Arc::new(create()))
            .collect();
        let directory = Arc::new(Directory {
            pages: pages.iter().map(Arc::downgrade).collect(),
            capacity,
            control: Control {
                alive: AtomicBool::new(true),
                valid: AtomicBool::new(true),
                reset: AtomicU64::new(1),
            },
        });
        Self {
            pages,
            directory,
            head: 0,
            tail: 0,
            len: 0,
            next_ordinal: 1,
        }
    }
    fn slot(&self, physical: usize) -> &Slot {
        self.pages[physical / PAGE_SLOTS].slot(physical % PAGE_SLOTS)
    }
    pub(super) fn len(&self) -> usize {
        self.len
    }
    #[cfg(test)]
    pub(super) fn known_storage_overhead(capacity: usize) -> usize {
        let pages = capacity.div_ceil(PAGE_SLOTS);
        pages
            * (std::mem::size_of::<Page>()
                + 2 * std::mem::size_of::<usize>()
                + std::mem::size_of::<Arc<Page>>()
                + std::mem::size_of::<std::sync::Weak<Page>>())
            + (pages * PAGE_SLOTS - capacity) * std::mem::size_of::<Slot>()
            + std::mem::size_of::<Self>()
            + std::mem::size_of::<Directory>()
            + 2 * std::mem::size_of::<usize>()
    }
    pub(super) fn front(&self) -> Option<Contribution> {
        (self.len > 0).then(|| Contribution::from_words(self.slot(self.head).writer_words()))
    }
    pub(super) fn pop_front(&mut self) -> Option<Contribution> {
        let value = self.front()?;
        self.head = (self.head + 1) % self.directory.capacity;
        self.len -= 1;
        Some(value)
    }
    pub(super) fn push_back(&mut self, value: Contribution) {
        assert!(
            self.len < self.directory.capacity,
            "the reducer reserves capacity before append"
        );
        let ordinal = if self.next_ordinal <= MAX_ORDINAL {
            let ordinal = self.next_ordinal;
            self.next_ordinal += 1;
            ordinal
        } else {
            self.directory.control.valid.store(false, Ordering::SeqCst);
            0
        };
        self.slot(self.tail).write(ordinal, value.words());
        self.tail = (self.tail + 1) % self.directory.capacity;
        self.len += 1;
    }
    pub(super) fn clear(&mut self) {
        self.len = 0;
        self.head = self.tail;
        let reset = self.directory.control.reset.load(Ordering::SeqCst);
        if let Some(next) = reset.checked_add(1) {
            self.directory.control.reset.store(next, Ordering::SeqCst);
        } else {
            self.directory.control.valid.store(false, Ordering::SeqCst);
        }
    }
    pub(super) fn capture(&self, expires: Instant) -> Result<Cursor, ReadError> {
        if self.directory.capacity > MAX_PROFILE {
            return Err(ReadError::Unsupported);
        }
        if !self.directory.control.valid.load(Ordering::SeqCst) {
            return Err(ReadError::Exhausted);
        }
        Ok(Cursor {
            directory: self.directory.clone(),
            reset: self.directory.control.reset.load(Ordering::SeqCst),
            head: self.head,
            len: self.len,
            first_ordinal: self.next_ordinal - self.len as u64,
            cancelled: Arc::new(AtomicBool::new(false)),
            expires,
        })
    }
}
impl Clone for ContributionRing {
    fn clone(&self) -> Self {
        let mut next = Self::new(self.directory.capacity);
        for offset in 0..self.len {
            next.push_back(Contribution::from_words(
                self.slot((self.head + offset) % self.directory.capacity)
                    .writer_words(),
            ));
        }
        next
    }
}
impl Drop for ContributionRing {
    fn drop(&mut self) {
        self.directory.control.alive.store(false, Ordering::SeqCst);
    }
}

#[cfg(test)]
#[path = "backing_protocol_spec.rs"]
mod protocol_spec;
#[cfg(test)]
#[path = "backing_spec.rs"]
mod spec;
