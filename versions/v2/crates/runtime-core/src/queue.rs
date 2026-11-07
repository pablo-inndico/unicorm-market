use std::collections::VecDeque;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct QueueSnapshot {
    pub capacity: usize,
    pub depth: usize,
    pub high_water_mark: usize,
    pub drops: u64,
    pub coalesced: u64,
    pub oldest_age_us: u64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum QueueStatus {
    Healthy,
    Degraded,
    Saturated,
}

impl QueueSnapshot {
    #[must_use]
    pub fn status(&self) -> QueueStatus {
        if self.capacity == 0 || self.depth >= self.capacity {
            QueueStatus::Saturated
        } else if self.drops > 0 || self.coalesced > 0 {
            QueueStatus::Degraded
        } else {
            QueueStatus::Healthy
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum QueueOutcome {
    Enqueued,
    Coalesced,
    Dropped,
}

pub struct BoundedQueue<T> {
    capacity: usize,
    values: VecDeque<(T, u64)>,
    drops: u64,
    coalesced: u64,
    high_water_mark: usize,
    last_observed_us: u64,
}

impl<T> BoundedQueue<T> {
    #[must_use]
    pub fn new(capacity: usize) -> Self {
        Self {
            capacity,
            values: VecDeque::with_capacity(capacity),
            drops: 0,
            coalesced: 0,
            high_water_mark: 0,
            last_observed_us: 0,
        }
    }

    pub fn push(&mut self, value: T, coalesce_latest: bool) -> QueueOutcome {
        self.push_at(value, coalesce_latest, 0)
    }

    pub fn push_at(&mut self, value: T, coalesce_latest: bool, observed_us: u64) -> QueueOutcome {
        self.last_observed_us = observed_us;
        if self.capacity == 0 {
            self.drops += 1;
            return QueueOutcome::Dropped;
        }
        if self.values.len() >= self.capacity {
            if coalesce_latest {
                let _ = self.values.pop_front();
                self.values.push_back((value, observed_us));
                self.coalesced += 1;
                return QueueOutcome::Coalesced;
            }
            self.drops += 1;
            return QueueOutcome::Dropped;
        }
        self.values.push_back((value, observed_us));
        self.high_water_mark = self.high_water_mark.max(self.values.len());
        QueueOutcome::Enqueued
    }

    pub fn record_drop(&mut self) {
        self.drops += 1;
    }

    #[must_use]
    pub fn snapshot(&self) -> QueueSnapshot {
        QueueSnapshot {
            capacity: self.capacity,
            depth: self.values.len(),
            high_water_mark: self.high_water_mark,
            drops: self.drops,
            coalesced: self.coalesced,
            oldest_age_us: self.values.front().map_or(0, |(_, enqueued_us)| {
                self.last_observed_us.saturating_sub(*enqueued_us)
            }),
        }
    }
}

#[cfg(test)]
#[path = "queue_spec.rs"]
mod spec;
