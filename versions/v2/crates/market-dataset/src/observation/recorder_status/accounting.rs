use std::sync::atomic::Ordering;
use v2_market_observation::ObservationFamily;

use super::ObservationRecorderLifecycle;
use crate::observation::{
    HistoricalDispositionAdmission, HistoricalOpenInterestDisposition, ObservationAdmission,
    ObservationLossLineage, ObservationRecorderSet,
};

/// In-memory ownership, not a promise of durability before successful close.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ObservationLossRetention {
    /// At least one bounded recorder lane owns the exact audit value.
    Exact,
    /// The recorder owns a bounded overflow count instead of exact lineage.
    Overflow,
    /// The caller still owns the evidence; it must not assume persistence.
    Unaccounted,
}

/// Admission and evidence ownership are independent: Unavailable may be retained.
#[must_use]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ObservationLossAccounting {
    pub admission: ObservationAdmission,
    pub retention: ObservationLossRetention,
}

/// Separately typed disposition admission and audit ownership; not a lost row.
#[must_use]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct HistoricalDispositionAccounting {
    pub admission: HistoricalDispositionAdmission,
    pub retention: ObservationLossRetention,
}

impl ObservationRecorderSet {
    /// Revokes exact-family accounting integrity without fabricating a market
    /// row or loss count. Atomic and allocation-free; successful close/COMPLETE
    /// is forbidden by the existing monotonic metadata state thereafter.
    pub fn mark_accounting_failed(&self, family: ObservationFamily) {
        self.families[usize::from(family.code() - 1)]
            .status
            .metadata_state
            .fetch_max(2, Ordering::AcqRel);
    }

    /// Retains a disposition once, independently of live-lane availability.
    /// Unavailable with retained ownership must not create another overflow.
    pub fn try_record_historical_disposition_accounted(
        &self,
        disposition: HistoricalOpenInterestDisposition,
    ) -> HistoricalDispositionAccounting {
        let recorder =
            &self.families[usize::from(ObservationFamily::HistoricalOpenInterest.code() - 1)];
        let kind = match disposition.validate() {
            Ok(kind) => kind,
            Err(reason) => {
                recorder.status.error(reason);
                recorder
                    .status
                    .metadata_state
                    .fetch_max(2, Ordering::AcqRel);
                return HistoricalDispositionAccounting {
                    admission: HistoricalDispositionAdmission::Unavailable,
                    retention: ObservationLossRetention::Unaccounted,
                };
            }
        };
        let retention = recorder.status.shadow_disposition(&disposition, kind);
        let Ok(lifecycle) = recorder.lifecycle.try_read() else {
            recorder
                .status
                .metadata_state
                .fetch_max(1, Ordering::AcqRel);
            return HistoricalDispositionAccounting {
                admission: HistoricalDispositionAdmission::Unavailable,
                retention,
            };
        };
        if lifecycle.sender.is_none()
            || recorder.status.lifecycle() != ObservationRecorderLifecycle::Running
        {
            recorder
                .status
                .metadata_state
                .fetch_max(1, Ordering::AcqRel);
            return HistoricalDispositionAccounting {
                admission: HistoricalDispositionAdmission::Unavailable,
                retention,
            };
        }
        let Ok(mut pending) = recorder.status.historical_dispositions.try_lock() else {
            super::saturating_increment(&recorder.status.disposition_overflow[kind.index()]);
            return HistoricalDispositionAccounting {
                admission: HistoricalDispositionAdmission::Overflowed,
                retention,
            };
        };
        if pending.len() == recorder.status.loss_capacity {
            super::saturating_increment(&recorder.status.disposition_overflow[kind.index()]);
            HistoricalDispositionAccounting {
                admission: HistoricalDispositionAdmission::Overflowed,
                retention,
            }
        } else {
            pending.push_back(disposition);
            HistoricalDispositionAccounting {
                admission: HistoricalDispositionAdmission::Recorded,
                retention: ObservationLossRetention::Exact,
            }
        }
    }

    /// Accounts lineage once across live/terminal alternatives. Do not add a
    /// second overflow merely because admission is Full or Unavailable.
    pub fn try_record_loss_accounted(
        &self,
        family: ObservationFamily,
        lineage: ObservationLossLineage,
    ) -> ObservationLossAccounting {
        let recorder = &self.families[usize::from(family.code() - 1)];
        if lineage.validate_for_family(family).is_err() {
            recorder
                .status
                .metadata_state
                .fetch_max(2, Ordering::AcqRel);
            return ObservationLossAccounting {
                admission: ObservationAdmission::Unavailable,
                retention: ObservationLossRetention::Unaccounted,
            };
        }
        let retention = recorder.status.shadow_loss(&lineage);
        let Ok(lifecycle) = recorder.lifecycle.try_read() else {
            recorder
                .status
                .metadata_state
                .fetch_max(1, Ordering::AcqRel);
            return ObservationLossAccounting {
                admission: ObservationAdmission::Unavailable,
                retention,
            };
        };
        if lifecycle.sender.is_none()
            || recorder.status.lifecycle() != ObservationRecorderLifecycle::Running
        {
            recorder
                .status
                .metadata_state
                .fetch_max(1, Ordering::AcqRel);
            return ObservationLossAccounting {
                admission: ObservationAdmission::Unavailable,
                retention,
            };
        }
        let exact = recorder.status.enqueue_loss(lineage);
        ObservationLossAccounting {
            admission: if exact {
                ObservationAdmission::Accepted
            } else {
                ObservationAdmission::Full
            },
            retention: if exact {
                ObservationLossRetention::Exact
            } else {
                retention
            },
        }
    }

    /// Retains overflow once in the live or terminal representation. A retained
    /// Unavailable outcome transfers ownership just like retained Accepted.
    pub fn try_record_lineage_overflow_accounted(
        &self,
        family: ObservationFamily,
        count: u64,
    ) -> ObservationLossAccounting {
        let recorder = &self.families[usize::from(family.code() - 1)];
        let _ = recorder.status.full_capture_lineage_overflow.fetch_update(
            Ordering::AcqRel,
            Ordering::Acquire,
            |value| Some(value.saturating_add(count)),
        );
        let admission = if recorder.status.lifecycle() == ObservationRecorderLifecycle::Running {
            let _ = recorder.status.lineage_overflow.fetch_update(
                Ordering::AcqRel,
                Ordering::Acquire,
                |value| Some(value.saturating_add(count)),
            );
            ObservationAdmission::Accepted
        } else {
            if count > 0 {
                recorder
                    .status
                    .metadata_state
                    .fetch_max(1, Ordering::AcqRel);
            }
            ObservationAdmission::Unavailable
        };
        ObservationLossAccounting {
            admission,
            retention: ObservationLossRetention::Overflow,
        }
    }
}
