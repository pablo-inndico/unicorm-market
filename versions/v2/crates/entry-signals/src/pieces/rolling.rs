//! Bounded rolling state for the pieces that read a window.
use std::collections::VecDeque;

/// The newest items of a stream, up to a fixed capacity.
#[derive(Clone, Debug, PartialEq)]
pub struct Rolling<T> {
    capacity: usize,
    items: VecDeque<T>,
}

impl<T: Clone> Rolling<T> {
    /// `None` without capacity.
    #[must_use]
    pub fn new(capacity: usize) -> Option<Self> {
        (capacity > 0).then(|| Self {
            capacity,
            items: VecDeque::with_capacity(capacity),
        })
    }
    /// Adds the newest item; the only way the state changes.
    pub fn push(&mut self, item: T) {
        if self.items.len() == self.capacity {
            self.items.pop_front();
        }
        self.items.push_back(item);
    }
    /// A frozen copy, oldest first.
    #[must_use]
    pub fn snapshot(&self) -> Vec<T> {
        self.items.iter().cloned().collect()
    }
    #[must_use]
    pub fn len(&self) -> usize {
        self.items.len()
    }
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }
}

impl Rolling<f64> {
    /// The largest value still in the window.
    #[must_use]
    pub fn peak(&self) -> Option<f64> {
        self.items.iter().copied().reduce(f64::max)
    }
}

#[cfg(test)]
#[path = "rolling_spec.rs"]
mod spec;
