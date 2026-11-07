use std::{
    fmt,
    sync::atomic::{AtomicU8, AtomicU16, Ordering},
};

pub(super) const MAX_FAILURE_BYTES: usize = 2_048;

/// Fixed leaf error: no arbitrary destructor or unbounded retained allocation.
#[derive(Clone, Copy, Eq, PartialEq)]
pub(in crate::observation_pipeline) struct BoundedFailure {
    length: u16,
    bytes: [u8; MAX_FAILURE_BYTES],
}

impl BoundedFailure {
    pub(in crate::observation_pipeline) fn new(reason: &str) -> Self {
        let reason = if reason.is_empty() {
            "unspecified failure"
        } else {
            reason
        };
        let mut end = reason.len().min(MAX_FAILURE_BYTES);
        while !reason.is_char_boundary(end) {
            end -= 1;
        }
        let mut value = Self {
            length: end as u16,
            bytes: [0; MAX_FAILURE_BYTES],
        };
        value.bytes[..end].copy_from_slice(&reason.as_bytes()[..end]);
        value
    }

    pub(in crate::observation_pipeline) fn as_str(&self) -> &str {
        std::str::from_utf8(&self.bytes[..usize::from(self.length)])
            .expect("validated bounded UTF-8")
    }
}

impl fmt::Debug for BoundedFailure {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_tuple("BoundedFailure")
            .field(&self.as_str())
            .finish()
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[allow(
    clippy::large_enum_variant,
    reason = "Inline fixed storage avoids allocating in cleanup metadata paths."
)]
pub(in crate::observation_pipeline) enum FailureRead {
    Empty,
    Delayed,
    Ready(BoundedFailure),
}

pub(in crate::observation_pipeline) struct FailureSlot {
    state: AtomicU8,
    length: AtomicU16,
    bytes: [AtomicU8; MAX_FAILURE_BYTES],
}

impl FailureSlot {
    pub(in crate::observation_pipeline) fn new() -> Self {
        Self {
            state: AtomicU8::new(0),
            length: AtomicU16::new(0),
            bytes: [const { AtomicU8::new(0) }; MAX_FAILURE_BYTES],
        }
    }

    pub(in crate::observation_pipeline) fn has_failure(&self) -> bool {
        self.state.load(Ordering::Acquire) != 0
    }

    pub(in crate::observation_pipeline) fn record(&self, reason: BoundedFailure) -> bool {
        self.record_with_observer(reason, || {})
    }

    #[cfg(test)]
    pub(in crate::observation_pipeline) fn record_observed(
        &self,
        reason: BoundedFailure,
        observer: impl FnOnce(),
    ) -> bool {
        self.record_with_observer(reason, observer)
    }

    fn record_with_observer(&self, reason: BoundedFailure, observer: impl FnOnce()) -> bool {
        if self
            .state
            .compare_exchange(0, 1, Ordering::AcqRel, Ordering::Acquire)
            .is_err()
        {
            return false;
        }
        observer();
        for (target, byte) in self.bytes.iter().zip(reason.bytes) {
            target.store(byte, Ordering::Relaxed);
        }
        self.length.store(reason.length, Ordering::Relaxed);
        self.state.store(2, Ordering::Release);
        true
    }

    pub(in crate::observation_pipeline) fn read(&self) -> FailureRead {
        match self.state.load(Ordering::Acquire) {
            0 => FailureRead::Empty,
            2 => {
                let mut reason = BoundedFailure {
                    length: self.length.load(Ordering::Relaxed),
                    bytes: [0; MAX_FAILURE_BYTES],
                };
                for (target, byte) in reason.bytes.iter_mut().zip(&self.bytes) {
                    *target = byte.load(Ordering::Relaxed);
                }
                FailureRead::Ready(reason)
            }
            _ => FailureRead::Delayed,
        }
    }
}
