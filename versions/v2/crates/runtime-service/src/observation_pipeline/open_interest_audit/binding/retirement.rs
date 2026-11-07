use std::sync::{Arc, MutexGuard, TryLockError, atomic::Ordering};

use v2_market_dataset::{ObservationLossRetention, ObservationRecorderSet};
use v2_market_observation::ObservationFamily;

use super::{CaptureBindingAuthority, CaptureEpoch, disposition_kind};

#[derive(Default)]
pub(super) struct RetirementState {
    pub(super) epoch: Option<RetiringEpoch>,
}

pub(super) struct RetiringEpoch {
    epoch: Arc<CaptureEpoch>,
    cursor: usize,
    in_flight: Option<ObservationFamily>,
}

/// Detected integrity failure is distinct from completed resource transfer.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct RetirementFailure {
    pub(crate) ready: bool,
}

/// Actor-local serialized control. Drop unlocks only; the authority retains
/// every epoch until an explicit handoff into the caller's owning actor slot.
pub(crate) struct RetirementControl<'a> {
    authority: &'a CaptureBindingAuthority,
    _publisher: MutexGuard<'a, ()>,
    poisoned: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum TransferPoint {
    BeforeQuiescence,
    Before(ObservationFamily),
    After(ObservationFamily),
}

impl CaptureBindingAuthority {
    /// Bounded acquisition for background recovery only; never a market
    /// callback/scanner operation. Busy ownership is Pending, not absent.
    pub(crate) fn try_retirement_control(&self) -> Option<RetirementControl<'_>> {
        let (guard, poisoned) = match self.publisher.try_lock() {
            Ok(guard) => (guard, false),
            Err(TryLockError::Poisoned(error)) => (error.into_inner(), true),
            Err(TryLockError::WouldBlock) => return None,
        };
        Some(RetirementControl {
            authority: self,
            _publisher: guard,
            poisoned,
        })
    }
}

impl RetirementControl<'_> {
    /// Ok(false/true): pending/ready. Err carries that same readiness plus
    /// monotonic detected failure. Ready never closes or disposes a recorder.
    pub(crate) fn poll(&mut self) -> Result<bool, RetirementFailure> {
        self.poll_observed(|_| {})
    }

    fn outcome(&self, ready: bool) -> Result<bool, RetirementFailure> {
        if self.authority.failed.load(Ordering::Acquire) {
            Err(RetirementFailure { ready })
        } else {
            Ok(ready)
        }
    }

    pub(super) fn poll_observed(
        &mut self,
        mut observe: impl FnMut(TransferPoint),
    ) -> Result<bool, RetirementFailure> {
        let mut poisoned = self.poisoned;
        if poisoned {
            self.authority.failed.store(true, Ordering::Release);
        }
        let mut retiring = match self.authority.retiring.try_lock() {
            Ok(guard) => guard,
            Err(TryLockError::Poisoned(error)) => {
                poisoned = true;
                self.authority.failed.store(true, Ordering::Release);
                error.into_inner()
            }
            Err(TryLockError::WouldBlock) => return self.outcome(false),
        };
        let mut current = match self.authority.current.try_write() {
            Ok(guard) => guard,
            Err(TryLockError::Poisoned(error)) => {
                poisoned = true;
                error.into_inner()
            }
            Err(TryLockError::WouldBlock) => return self.outcome(false),
        };
        if poisoned {
            self.authority.failed.store(true, Ordering::Release);
            if let Some(epoch) = current.as_ref() {
                invalidate(epoch);
            }
            if let Some(retiring) = retiring.epoch.as_ref() {
                invalidate(&retiring.epoch);
            }
            self.authority.current.clear_poison();
            self.authority.retiring.clear_poison();
            self.authority.publisher.clear_poison();
            self.poisoned = false;
        }
        if retiring.epoch.is_none() {
            if let Some(epoch) = current.as_ref() {
                epoch.accepting.store(false, Ordering::Release);
            }
            retiring.epoch = current.take().map(|epoch| RetiringEpoch {
                epoch,
                cursor: 0,
                in_flight: None,
            });
        }
        drop(current);
        let Some(retiring) = retiring.epoch.as_mut() else {
            return self.outcome(true);
        };
        if retiring.epoch.accounting_failures.load(Ordering::Acquire) != 0 {
            self.authority.failed.store(true, Ordering::Release);
        }
        let ready = retiring.poll(&mut observe, &self.authority.failed);
        self.outcome(ready)
    }

    /// Populate an EMPTY retained actor slot BEFORE clearing epoch ownership.
    /// No recorder can be implicitly closed by polling or controller Drop.
    pub(crate) fn take_completed(
        &mut self,
        destination: &mut Option<Arc<ObservationRecorderSet>>,
    ) -> bool {
        self.take_completed_with_permit(destination, &mut None)
    }

    pub(crate) fn take_completed_with_permit(
        &mut self,
        destination: &mut Option<Arc<ObservationRecorderSet>>,
        permit: &mut Option<super::FinalizationPermit>,
    ) -> bool {
        if destination.is_some() || permit.is_some() {
            return false;
        }
        let Ok(mut retiring) = self.authority.retiring.try_lock() else {
            return false;
        };
        if let Some(epoch) = retiring.epoch.as_ref() {
            if !epoch.done() {
                return false;
            }
            *destination = Some(epoch.epoch.recorder.clone());
            *permit = Some(self.authority.finalization.permit(epoch.epoch.generation));
            retiring.epoch.take(); // Destination already prevents recorder Drop.
        }
        true
    }

    pub(super) fn try_install(
        &mut self,
        next: &mut Option<Arc<ObservationRecorderSet>>,
    ) -> Result<bool, ()> {
        let Ok(retiring) = self.authority.retiring.try_lock() else {
            return Ok(false);
        };
        if retiring.epoch.is_some() {
            return Ok(false);
        }
        let Ok(mut current) = self.authority.current.try_write() else {
            return Ok(false);
        };
        if current.is_some() {
            return Ok(false);
        }
        if next.is_some() {
            let Some(generation) = self.authority.finalization.next_generation() else {
                self.authority.failed.store(true, Ordering::Release);
                return Err(());
            };
            *current = next
                .take()
                .map(|recorder| CaptureEpoch::new(recorder, generation));
        }
        Ok(true)
    }
}

impl RetiringEpoch {
    fn done(&self) -> bool {
        self.cursor == ObservationFamily::ALL.len() + 4 && self.in_flight.is_none()
    }

    fn poll(
        &mut self,
        observe: &mut impl FnMut(TransferPoint),
        failed: &std::sync::atomic::AtomicBool,
    ) -> bool {
        let epoch = &self.epoch;
        if let Some(family) = self.in_flight.take() {
            // The preceding call's retention is uncertain. Never replay an
            // irreversible transfer; preserve explicit unaccounted quality.
            epoch.recorder.mark_accounting_failed(family);
            failed.store(true, Ordering::Release);
        }
        observe(TransferPoint::BeforeQuiescence);
        if epoch.producers.load(Ordering::Acquire) != 0
            || epoch.consumers.load(Ordering::Acquire) != 0
        {
            return false;
        }
        while self.cursor < ObservationFamily::ALL.len() + 4 {
            let index = self.cursor;
            let (family, count) = if index < ObservationFamily::ALL.len() {
                let family = ObservationFamily::ALL[index];
                if epoch.accounting_failures.load(Ordering::Acquire) & (1 << index) != 0 {
                    epoch.recorder.mark_accounting_failed(family);
                    // This scan follows the final consumer's release. The
                    // earlier mask read may have preceded its last failure.
                    failed.store(true, Ordering::Release);
                }
                (
                    family,
                    epoch.lineage_overflow[index].load(Ordering::Acquire),
                )
            } else {
                (
                    ObservationFamily::HistoricalOpenInterest,
                    epoch.disposition_overflow[index - ObservationFamily::ALL.len()]
                        .load(Ordering::Acquire),
                )
            };
            if count == 0 {
                self.cursor += 1;
                continue;
            }
            observe(TransferPoint::Before(family));
            self.cursor += 1;
            self.in_flight = Some(family);
            if index < ObservationFamily::ALL.len() {
                let result = epoch
                    .recorder
                    .try_record_lineage_overflow_accounted(family, count);
                if result.retention == ObservationLossRetention::Unaccounted {
                    epoch.recorder.mark_accounting_failed(family);
                    failed.store(true, Ordering::Release);
                }
            } else {
                let _ = epoch.recorder.try_record_historical_disposition_overflow(
                    disposition_kind(index - ObservationFamily::ALL.len()),
                    count,
                );
            }
            observe(TransferPoint::After(family));
            self.in_flight = None;
        }
        self.done()
    }
}

fn invalidate(epoch: &CaptureEpoch) {
    epoch
        .accounting_failures
        .fetch_or((1 << ObservationFamily::ALL.len()) - 1, Ordering::AcqRel);
    for family in ObservationFamily::ALL {
        epoch.recorder.mark_accounting_failed(family);
    }
}
