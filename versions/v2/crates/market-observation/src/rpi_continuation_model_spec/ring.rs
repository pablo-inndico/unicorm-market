use super::*;

pub(super) struct Ring {
    pub(super) pages: Vec<Arc<Page>>,
    pub(super) directory: Arc<Directory>,
    pub(super) capacity: usize,
    pub(super) head: usize,
    tail: usize,
    pub(super) len: usize,
    pub(super) next_ordinal: u64,
    pub(super) released_bytes: Arc<AtomicUsize>,
}

impl Ring {
    pub(super) fn new(capacity: usize, instance: u64) -> Self {
        assert!((1..=MAX_PROFILE).contains(&capacity) && instance > 0);
        let released_bytes = Arc::new(AtomicUsize::new(0));
        let pages: Vec<_> = (0..capacity.div_ceil(PAGE_SLOTS))
            .map(|_| {
                Arc::new(Page {
                    slots: Some(Box::new(std::array::from_fn(|_| Slot::new()))),
                    released_bytes: released_bytes.clone(),
                })
            })
            .collect();
        let directory = Arc::new(Directory {
            pages: pages.iter().map(Arc::downgrade).collect(),
            control: Arc::new(Control {
                alive: AtomicBool::new(true),
                valid: AtomicBool::new(true),
                reset: AtomicU64::new(1),
                instance,
            }),
            capacity,
        });
        Self {
            pages,
            directory,
            capacity,
            head: 0,
            tail: 0,
            len: 0,
            next_ordinal: 1,
            released_bytes,
        }
    }

    fn slot(&self, physical: usize) -> &Slot {
        self.pages[physical / PAGE_SLOTS].slot(physical % PAGE_SLOTS)
    }

    pub(super) fn pop_front(&mut self) -> Option<Words> {
        if self.len == 0 {
            return None;
        }
        let words = self.slot(self.head).writer_words();
        self.head = (self.head + 1) % self.capacity;
        self.len -= 1;
        Some(words)
    }

    pub(super) fn push(&mut self, words: Words) -> Option<Words> {
        let evicted = (self.len == self.capacity).then(|| self.pop_front().unwrap());
        let ordinal = if self.next_ordinal <= MAX_ORDINAL {
            let ordinal = self.next_ordinal;
            self.next_ordinal += 1;
            ordinal
        } else {
            self.directory.control.valid.store(false, Ordering::SeqCst);
            0 // permanent export invalidation; single-writer live data continues
        };
        self.slot(self.tail).write(ordinal, words);
        self.tail = (self.tail + 1) % self.capacity;
        self.len += 1;
        evicted
    }

    pub(super) fn reset(&mut self) {
        self.len = 0;
        self.head = self.tail;
        let current = self.directory.control.reset.load(Ordering::SeqCst);
        if let Some(next) = current.checked_add(1) {
            self.directory.control.reset.store(next, Ordering::SeqCst);
        } else {
            self.directory.control.valid.store(false, Ordering::SeqCst);
        }
    }

    /// Caller is the unique writer at an explicit processing fence. Every
    /// non-atomic header/scalar is copied here, never read live by a cursor.
    pub(super) fn snapshot(
        &self,
        fence: u64,
        scalar_bits: [u64; 8],
        ttl: Duration,
    ) -> Result<Cursor, ReadError> {
        if !self.directory.control.valid.load(Ordering::SeqCst) {
            return Err(ReadError::Exhausted);
        }
        Ok(Cursor {
            directory: self.directory.clone(),
            instance: self.directory.control.instance,
            reset: self.directory.control.reset.load(Ordering::SeqCst),
            head: self.head,
            len: self.len,
            first_ordinal: self.next_ordinal - self.len as u64,
            fence,
            scalar_bits,
            cancelled: Arc::new(AtomicBool::new(false)),
            expires: Instant::now() + ttl,
        })
    }

    pub(super) fn deep_clone(&self, instance: u64) -> Self {
        assert_ne!(instance, self.directory.control.instance);
        let mut next = Self::new(self.capacity, instance);
        for offset in 0..self.len {
            next.push(
                self.slot((self.head + offset) % self.capacity)
                    .writer_words(),
            );
        }
        next
    }
}

impl Drop for Ring {
    fn drop(&mut self) {
        self.directory.control.alive.store(false, Ordering::SeqCst);
    }
}
