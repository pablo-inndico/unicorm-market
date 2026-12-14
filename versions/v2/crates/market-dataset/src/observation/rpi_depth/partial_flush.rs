//! Bounded partial-batch age; independent of future admissions and sender closure.
use std::{
    sync::mpsc::{Receiver, RecvTimeoutError},
    time::{Duration, Instant},
};

const PARTIAL_BATCH_AGE_US: u64 = 100_000;
const MAX_AGE: Duration = Duration::from_micros(PARTIAL_BATCH_AGE_US);

pub(super) enum Next<T> {
    Message(T),
    Flush,
    Closed,
}

#[derive(Default)]
pub(super) struct PartialFlush {
    first_row_at: Option<Instant>,
}

impl PartialFlush {
    pub(super) fn receive<T>(&self, receiver: &Receiver<T>, item_full: bool) -> Next<T> {
        if item_full || self.due() {
            return Next::Flush;
        }
        let next = match self.first_row_at {
            Some(first) => receiver.recv_timeout(MAX_AGE.saturating_sub(first.elapsed())),
            None => receiver.recv().map_err(|_| RecvTimeoutError::Disconnected),
        };
        match next {
            Ok(message) => Next::Message(message),
            Err(RecvTimeoutError::Timeout) => Next::Flush,
            Err(RecvTimeoutError::Disconnected) => Next::Closed,
        }
    }

    pub(super) fn due(&self) -> bool {
        self.first_row_at
            .is_some_and(|first| first.elapsed() >= MAX_AGE)
    }

    pub(super) fn pushed(&mut self) {
        self.first_row_at.get_or_insert_with(Instant::now);
    }

    pub(super) fn clear(&mut self) {
        self.first_row_at = None;
    }
}
