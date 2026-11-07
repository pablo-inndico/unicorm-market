use std::collections::VecDeque;

/// Input carrying one deterministic sequence identity.
pub trait Sequenced {
    fn sequence(&self) -> u64;
}

/// Pure reducer whose retained state has a fixed configured bound.
pub trait BoundedReducer<Input> {
    type Snapshot: Clone + PartialEq;

    fn apply(&mut self, input: Input);
    fn snapshot(&self) -> Self::Snapshot;
    fn reset(&mut self);
    fn capacity(&self) -> usize;
}

/// Deterministic newest-N sequence window shared by incremental reducers.
#[derive(Clone, Debug)]
pub struct BoundedSequenceWindow<T> {
    capacity: usize,
    values: VecDeque<T>,
    last_sequence: Option<u64>,
}

impl<T: Sequenced> BoundedSequenceWindow<T> {
    pub fn new(capacity: usize) -> Option<Self> {
        (capacity > 0).then(|| Self {
            capacity,
            values: VecDeque::with_capacity(capacity),
            last_sequence: None,
        })
    }

    /// Inserts a strictly newer value and returns any bounded eviction.
    pub fn push(&mut self, value: T) -> Result<Option<T>, T> {
        if self
            .last_sequence
            .is_some_and(|last| value.sequence() <= last)
        {
            return Err(value);
        }
        let evicted = (self.values.len() == self.capacity)
            .then(|| self.values.pop_front())
            .flatten();
        self.last_sequence = Some(value.sequence());
        self.values.push_back(value);
        Ok(evicted)
    }

    #[must_use]
    pub fn values(&self) -> &VecDeque<T> {
        &self.values
    }

    #[must_use]
    pub const fn capacity(&self) -> usize {
        self.capacity
    }

    pub fn clear(&mut self) {
        self.values.clear();
        self.last_sequence = None;
    }
}
