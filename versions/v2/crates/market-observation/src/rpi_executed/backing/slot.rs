use super::super::Contribution;
use std::sync::atomic::{AtomicU64, Ordering};

pub(super) const PAGE_SLOTS: usize = 128;
pub(super) type Words = [u64; 4];

#[derive(Debug)]
pub(super) struct Slot {
    tag: AtomicU64,
    payload: [AtomicU64; 4],
}
impl Slot {
    pub(super) fn new() -> Self {
        Self {
            tag: AtomicU64::new(0),
            payload: std::array::from_fn(|_| AtomicU64::new(0)),
        }
    }
    pub(super) fn write(&self, ordinal: u64, words: Words) {
        self.tag.store(ordinal << 1, Ordering::SeqCst);
        for (target, value) in self.payload.iter().zip(words) {
            target.store(value, Ordering::SeqCst);
        }
        self.tag.store((ordinal << 1) | 1, Ordering::SeqCst);
    }
    pub(super) fn writer_words(&self) -> Words {
        std::array::from_fn(|i| self.payload[i].load(Ordering::SeqCst))
    }
    pub(super) fn read(&self, ordinal: u64) -> Option<Words> {
        self.read_observed(ordinal, |_| {})
    }
    pub(super) fn read_observed(
        &self,
        ordinal: u64,
        mut observe: impl FnMut(usize),
    ) -> Option<Words> {
        if self.tag.load(Ordering::SeqCst) != ((ordinal << 1) | 1) {
            return None;
        }
        observe(0);
        let mut words = [0; 4];
        for (i, word) in words.iter_mut().enumerate() {
            *word = self.payload[i].load(Ordering::SeqCst);
            observe(i + 1);
        }
        (self.tag.load(Ordering::SeqCst) == ((ordinal << 1) | 1)).then_some(words)
    }
}

#[derive(Debug)]
pub(super) struct Page {
    slots: Option<Box<[Slot; PAGE_SLOTS]>>,
    #[cfg(test)]
    pub(super) released_bytes: Option<std::sync::Arc<std::sync::atomic::AtomicUsize>>,
}
impl Page {
    pub(super) fn new() -> Self {
        Self {
            slots: Some(Box::new(std::array::from_fn(|_| Slot::new()))),
            #[cfg(test)]
            released_bytes: None,
        }
    }
    pub(super) fn slot(&self, index: usize) -> &Slot {
        &self.slots.as_ref().expect("live page")[index]
    }
}
impl Drop for Page {
    fn drop(&mut self) {
        drop(self.slots.take());
        #[cfg(test)]
        if let Some(released) = &self.released_bytes {
            released.fetch_add(std::mem::size_of::<[Slot; PAGE_SLOTS]>(), Ordering::SeqCst);
        }
    }
}

impl Contribution {
    pub(in crate::rpi_executed) fn words(self) -> Words {
        [
            self.receive_time_us,
            self.total_quantity.to_bits(),
            self.rpi_quantity.unwrap_or_default().to_bits(),
            if self.rpi_quantity.is_some() {
                0
            } else if self.missing_provider_quantity {
                1
            } else {
                2
            },
        ]
    }
    pub(in crate::rpi_executed) fn from_words(words: Words) -> Self {
        Self {
            receive_time_us: words[0],
            total_quantity: f64::from_bits(words[1]),
            rpi_quantity: (words[3] == 0).then(|| f64::from_bits(words[2])),
            missing_provider_quantity: words[3] == 1,
        }
    }
}
