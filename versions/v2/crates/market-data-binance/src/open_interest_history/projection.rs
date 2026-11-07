use std::sync::{
    Arc,
    atomic::{AtomicU64, Ordering},
};

const REQUEST_PROJECTION_MAX_TURNS: usize = 8;

/// One coherent control-plane projection consumed by a historical request.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct HistoricalRequestProjection {
    pub(crate) source_revision: u64,
    pub(crate) source_fingerprint: u64,
    pub(crate) future_tolerance_us: u64,
}

#[derive(Debug)]
struct HistoricalRequestProjectionState {
    sequence: AtomicU64,
    source_revision: AtomicU64,
    source_fingerprint: AtomicU64,
    future_tolerance_us: AtomicU64,
}

/// History-only bounded seqlock for the complete request projection.
#[derive(Clone, Debug)]
pub(crate) struct HistoricalRequestProjectionAuthority {
    state: Arc<HistoricalRequestProjectionState>,
}

impl HistoricalRequestProjectionAuthority {
    pub(crate) fn new(
        source_revision: u64,
        source_fingerprint: u64,
        future_tolerance_us: u64,
    ) -> Self {
        Self {
            state: Arc::new(HistoricalRequestProjectionState {
                sequence: AtomicU64::new(0),
                source_revision: AtomicU64::new(source_revision),
                source_fingerprint: AtomicU64::new(source_fingerprint),
                future_tolerance_us: AtomicU64::new(future_tolerance_us),
            }),
        }
    }

    pub(crate) fn load(&self) -> Result<HistoricalRequestProjection, String> {
        for _ in 0..REQUEST_PROJECTION_MAX_TURNS {
            let before = self.state.sequence.load(Ordering::SeqCst);
            if before & 1 == 1 {
                continue;
            }
            let value = HistoricalRequestProjection {
                source_revision: self.state.source_revision.load(Ordering::SeqCst),
                source_fingerprint: self.state.source_fingerprint.load(Ordering::SeqCst),
                future_tolerance_us: self.state.future_tolerance_us.load(Ordering::SeqCst),
            };
            if before == self.state.sequence.load(Ordering::SeqCst) {
                return Ok(value);
            }
        }
        Err("historical OI request projection contended".to_owned())
    }

    pub(crate) fn update(
        &self,
        source_revision: u64,
        source_fingerprint: u64,
        future_tolerance_us: u64,
    ) -> Result<(), String> {
        if future_tolerance_us == 0 {
            return Err("invalid historical OI future tolerance".to_owned());
        }
        for _ in 0..REQUEST_PROJECTION_MAX_TURNS {
            let current = self.state.sequence.load(Ordering::SeqCst);
            if current & 1 == 1 {
                continue;
            }
            let Some(writing) = current.checked_add(1) else {
                return Err("historical OI request projection sequence exhausted".to_owned());
            };
            let Some(published) = current.checked_add(2) else {
                return Err("historical OI request projection sequence exhausted".to_owned());
            };
            if self
                .state
                .sequence
                .compare_exchange(current, writing, Ordering::SeqCst, Ordering::SeqCst)
                .is_err()
            {
                continue;
            }
            self.state
                .source_revision
                .store(source_revision, Ordering::SeqCst);
            self.state
                .source_fingerprint
                .store(source_fingerprint, Ordering::SeqCst);
            self.state
                .future_tolerance_us
                .store(future_tolerance_us, Ordering::SeqCst);
            self.state.sequence.store(published, Ordering::SeqCst);
            return Ok(());
        }
        Err("historical OI request projection contended".to_owned())
    }

    #[cfg(test)]
    pub(crate) fn force_sequence_for_test(&self, sequence: u64) {
        self.state.sequence.store(sequence, Ordering::SeqCst);
    }
}
