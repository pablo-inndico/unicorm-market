use std::sync::{MutexGuard, TryLockError, atomic::Ordering};
use v2_market_observation::ObservationFamily;

use super::{AuditTelemetry, CaptureBinding, HistoricalAuditItem, saturating_increment};

impl AuditTelemetry {
    pub(super) fn poison_known(&self) -> bool {
        if self.fallback.is_poisoned() {
            self.poisoned.store(true, Ordering::Release);
        }
        self.poisoned.load(Ordering::Acquire)
    }

    pub(super) fn fallback_guard(
        &self,
    ) -> Option<MutexGuard<'_, std::collections::VecDeque<HistoricalAuditItem>>> {
        match self.fallback.try_lock() {
            Ok(guard) => Some(guard),
            Err(TryLockError::Poisoned(error)) => {
                self.poisoned.store(true, Ordering::Release);
                Some(error.into_inner())
            }
            Err(TryLockError::WouldBlock) => None,
        }
    }

    pub(super) fn note_poisoned_binding(&self, binding: &CaptureBinding) {
        if self.poison_known() {
            binding.note_accounting_failed(ObservationFamily::HistoricalOpenInterest);
        }
    }

    pub(super) fn overflow(&self, item: &HistoricalAuditItem) {
        self.note_poisoned_binding(&item.binding);
        item.binding.note_overflow(item);
        saturating_increment(&self.dropped);
    }
}
