use std::sync::{
    Arc, Mutex, RwLock, TryLockError,
    atomic::{AtomicBool, AtomicU16, AtomicU64, AtomicUsize, Ordering},
};

use v2_market_dataset::{
    BaseCaptureRunId, HistoricalOpenInterestDispositionKind, ObservationRecorderSet,
};
use v2_market_observation::ObservationFamily;

use super::HistoricalAuditItem;

mod failure;
pub(crate) use failure::CaptureBindingFailureReason;
mod finalization;
mod retirement;
pub(crate) use finalization::FinalizationPermit;

struct CaptureEpoch {
    id: BaseCaptureRunId,
    recorder: Arc<ObservationRecorderSet>,
    accepting: AtomicBool,
    producers: AtomicUsize,
    consumers: AtomicUsize,
    lineage_overflow: [AtomicU64; ObservationFamily::ALL.len()],
    disposition_overflow: [AtomicU64; 4],
    accounting_failures: AtomicU16,
    generation: u64,
}

impl CaptureEpoch {
    fn new(recorder: Arc<ObservationRecorderSet>, generation: u64) -> Arc<Self> {
        Arc::new(Self {
            id: recorder.base_capture_run_id().clone(),
            recorder,
            accepting: AtomicBool::new(true),
            producers: AtomicUsize::new(0),
            consumers: AtomicUsize::new(0),
            lineage_overflow: std::array::from_fn(|_| AtomicU64::new(0)),
            disposition_overflow: std::array::from_fn(|_| AtomicU64::new(0)),
            accounting_failures: AtomicU16::new(0),
            generation,
        })
    }
}

#[derive(Clone, Default)]
pub(crate) struct CaptureBindingAuthority {
    current: Arc<RwLock<Option<Arc<CaptureEpoch>>>>,
    retiring: Arc<Mutex<retirement::RetirementState>>,
    publisher: Arc<Mutex<()>>,
    failed: Arc<AtomicBool>,
    finalization: finalization::FinalizationState,
}

pub(crate) struct CaptureBinding {
    epoch: Option<Arc<CaptureEpoch>>,
    failure: Option<CaptureBindingFailureReason>,
}

impl Clone for CaptureBinding {
    fn clone(&self) -> Self {
        if let Some(epoch) = self.epoch.as_ref() {
            epoch.consumers.fetch_add(1, Ordering::AcqRel);
        }
        Self {
            epoch: self.epoch.clone(),
            failure: self.failure,
        }
    }
}

impl std::fmt::Debug for CaptureBinding {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("CaptureBinding")
            .field("id", &self.id())
            .field("bound", &self.epoch.is_some())
            .finish()
    }
}

impl CaptureBindingAuthority {
    pub(super) fn bind(&self) -> CaptureBinding {
        self.bind_observed(|| {})
    }

    fn bind_observed(&self, observe: impl FnOnce()) -> CaptureBinding {
        let current = match self.current.try_read() {
            Ok(current) => current,
            Err(TryLockError::WouldBlock) => {
                return CaptureBinding::unbound_with_reason(
                    CaptureBindingFailureReason::AuthorityContended,
                );
            }
            Err(TryLockError::Poisoned(_)) => {
                return CaptureBinding::unbound_with_reason(
                    CaptureBindingFailureReason::AuthorityPoisoned,
                );
            }
        };
        let Some(epoch) = current.as_ref() else {
            return CaptureBinding::unbound_with_reason(
                CaptureBindingFailureReason::AuthorityNoEpoch,
            );
        };
        observe();
        epoch.producers.fetch_add(1, Ordering::AcqRel);
        if !epoch.accepting.load(Ordering::Acquire) {
            epoch.producers.fetch_sub(1, Ordering::Release);
            return CaptureBinding::unbound_with_reason(
                CaptureBindingFailureReason::AuthorityRevoked,
            );
        }
        epoch.consumers.fetch_add(1, Ordering::AcqRel);
        let binding = CaptureBinding {
            epoch: Some(Arc::clone(epoch)),
            failure: None,
        };
        epoch.producers.fetch_sub(1, Ordering::Release);
        // Current remains read-locked until selected ownership is registered.
        // Cleanup uses try_write, so this never makes admission wait.
        drop(current);
        binding
    }

    pub(crate) fn bind_exact(&self, expected: &str) -> CaptureBinding {
        let binding = self.bind();
        match binding.id() {
            None => binding,
            Some(id) if id.as_str() == expected => binding,
            _ => CaptureBinding::unbound_with_reason(
                CaptureBindingFailureReason::AuthorityIdMismatch,
            ),
        }
    }

    pub(crate) fn publish(&self, recorder: Option<Arc<ObservationRecorderSet>>) -> bool {
        // Compatibility entry point: background-only and deliberately waiting.
        // Recovery uses the bounded controller and its retained actor slot.
        let mut next = recorder;
        let mut controller = loop {
            if let Some(controller) = self.try_retirement_control() {
                break controller;
            }
            std::thread::yield_now();
        };
        loop {
            if !controller.poll().unwrap_or_else(|failure| failure.ready) {
                std::thread::yield_now();
                continue;
            }
            let mut retired = None;
            if !controller.take_completed(&mut retired) {
                continue;
            }
            // Explicit background disposal, OUTSIDE bounded poll/current/
            // retirement guards. Keep publication serialized until install.
            drop(retired);
            match controller.try_install(&mut next) {
                Ok(true) => return true,
                Ok(false) => {}
                Err(()) => return false,
            }
        }
    }

    /// Conservative: an uninspectable current state may still own an epoch.
    pub(crate) fn has_active_epoch(&self) -> bool {
        self.current
            .try_read()
            .map_or(true, |value| value.is_some())
    }

    pub(crate) fn is_quiescent(&self) -> bool {
        let Ok(_publisher) = self.publisher.try_lock() else {
            return false;
        };
        let Ok(retiring) = self.retiring.try_lock() else {
            return false;
        };
        retiring.epoch.is_none() && !self.has_active_epoch()
    }
}

impl CaptureBinding {
    /// Monotonic epoch-local quality; never a storage call on publication.
    pub(crate) fn note_accounting_failed(&self, family: ObservationFamily) {
        if let Some(epoch) = self.epoch.as_ref() {
            epoch
                .accounting_failures
                .fetch_or(1 << (family.code() - 1), Ordering::Release);
        }
    }

    pub(crate) fn unbound() -> Self {
        Self::unbound_with_reason(CaptureBindingFailureReason::Unobserved)
    }

    pub(crate) fn unbound_with_reason(reason: CaptureBindingFailureReason) -> Self {
        Self {
            epoch: None,
            failure: Some(reason),
        }
    }

    #[cfg(test)]
    pub(crate) fn failure_reason(&self) -> Option<CaptureBindingFailureReason> {
        self.failure
    }

    pub(crate) fn id(&self) -> Option<&BaseCaptureRunId> {
        self.epoch.as_ref().map(|epoch| &epoch.id)
    }

    pub(crate) fn recorder(&self) -> Option<&ObservationRecorderSet> {
        self.epoch.as_ref().map(|epoch| epoch.recorder.as_ref())
    }

    pub(super) fn note_overflow(&self, item: &HistoricalAuditItem) {
        if item.lineage.is_some() {
            self.note_lineage_overflow();
        }
        if let Some(disposition) = item.disposition.as_ref() {
            self.note_disposition_overflow(disposition.kind_code);
        }
    }

    pub(crate) fn note_lineage_overflow(&self) {
        self.note_family_lineage_overflow(ObservationFamily::HistoricalOpenInterest);
    }

    pub(crate) fn note_family_lineage_overflow(&self, family: ObservationFamily) {
        if let Some(epoch) = self.epoch.as_ref() {
            saturating_increment(&epoch.lineage_overflow[usize::from(family.code() - 1)]);
        }
    }

    pub(crate) fn note_disposition_overflow(&self, kind_code: u16) {
        if let (Some(epoch), Some(kind)) =
            (self.epoch.as_ref(), disposition_kind_from_code(kind_code))
        {
            saturating_increment(&epoch.disposition_overflow[kind as usize - 1]);
        }
    }
}

impl Drop for CaptureBinding {
    fn drop(&mut self) {
        if let Some(epoch) = self.epoch.take() {
            epoch.consumers.fetch_sub(1, Ordering::Release);
        }
    }
}

fn saturating_increment(counter: &AtomicU64) {
    let _ = counter.fetch_update(Ordering::AcqRel, Ordering::Acquire, |value| {
        Some(value.saturating_add(1))
    });
}

fn disposition_kind(index: usize) -> HistoricalOpenInterestDispositionKind {
    match index {
        0 => HistoricalOpenInterestDispositionKind::ExactDuplicate,
        1 => HistoricalOpenInterestDispositionKind::ChangedTuple,
        2 => HistoricalOpenInterestDispositionKind::TemporalRegression,
        _ => HistoricalOpenInterestDispositionKind::SettingsMismatch,
    }
}

fn disposition_kind_from_code(code: u16) -> Option<HistoricalOpenInterestDispositionKind> {
    match code {
        1 => Some(HistoricalOpenInterestDispositionKind::ExactDuplicate),
        2 => Some(HistoricalOpenInterestDispositionKind::ChangedTuple),
        3 => Some(HistoricalOpenInterestDispositionKind::TemporalRegression),
        4 => Some(HistoricalOpenInterestDispositionKind::SettingsMismatch),
        _ => None,
    }
}

#[cfg(test)]
mod failure_spec;
#[cfg(test)]
mod retirement_spec;
