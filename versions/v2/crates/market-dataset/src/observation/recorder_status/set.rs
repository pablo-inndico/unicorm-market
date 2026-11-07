use std::sync::atomic::Ordering;

use v2_market_observation::ObservationFamily;

use super::{ObservationRecorderLifecycle, ObservationRecorderStatus};
use crate::observation::{
    HistoricalDispositionAdmission, HistoricalOpenInterestDisposition, ObservationAdmission,
    ObservationLossLineage, ObservationRecorderSet,
};

impl ObservationRecorderSet {
    #[cfg(test)]
    pub(crate) fn historical_uncommitted_tickets(&self) -> usize {
        let recorder = &self.families[usize::from(
            v2_market_observation::ObservationFamily::HistoricalOpenInterest.code() - 1,
        )];
        recorder
            .status
            .historical_tickets
            .lock()
            .map_or(usize::MAX, |tickets| tickets.len())
    }

    pub fn status(&self, family: ObservationFamily) -> ObservationRecorderStatus {
        let recorder = &self.families[usize::from(family.code() - 1)];
        let last_error = recorder.status.error_snapshot();
        let sender_available = recorder
            .lifecycle
            .try_read()
            .is_ok_and(|lifecycle| lifecycle.sender.is_some());
        let lifecycle_state = recorder.status.lifecycle();
        ObservationRecorderStatus {
            family,
            available: sender_available
                && last_error.is_none()
                && lifecycle_state == ObservationRecorderLifecycle::Running,
            capacity: recorder.status.capacity,
            depth: recorder.status.depth.load(Ordering::Relaxed),
            high_water: recorder.status.high_water.load(Ordering::Relaxed),
            byte_capacity: recorder.status.byte_capacity,
            bytes: recorder.status.bytes.load(Ordering::Relaxed),
            byte_high_water: recorder.status.byte_high_water.load(Ordering::Relaxed),
            drops: recorder.status.drops.load(Ordering::Relaxed),
            lineage_overflow: recorder.status.lineage_overflow.load(Ordering::Relaxed),
            segments: recorder.status.segments.load(Ordering::Relaxed),
            records: recorder.status.records.load(Ordering::Relaxed),
            market_records: recorder.status.market_records.load(Ordering::Relaxed),
            complete: recorder.status.complete.load(Ordering::Acquire) == 1,
            last_error,
            lifecycle: lifecycle_state,
        }
    }

    pub fn try_record_loss(
        &self,
        family: ObservationFamily,
        lineage: ObservationLossLineage,
    ) -> ObservationAdmission {
        self.try_record_loss_accounted(family, lineage).admission
    }

    pub fn try_record_lineage_overflow(
        &self,
        family: ObservationFamily,
        count: u64,
    ) -> ObservationAdmission {
        self.try_record_lineage_overflow_accounted(family, count)
            .admission
    }

    pub fn try_record_historical_disposition_overflow(
        &self,
        kind: crate::observation::HistoricalOpenInterestDispositionKind,
        count: u64,
    ) -> HistoricalDispositionAdmission {
        let recorder = &self.families[usize::from(
            v2_market_observation::ObservationFamily::HistoricalOpenInterest.code() - 1,
        )];
        let _ = recorder.status.full_capture_disposition_overflow[kind.index()].fetch_update(
            Ordering::AcqRel,
            Ordering::Acquire,
            |value| Some(value.saturating_add(count)),
        );
        if recorder.status.lifecycle() != ObservationRecorderLifecycle::Running {
            if count > 0 {
                recorder
                    .status
                    .metadata_state
                    .fetch_max(1, Ordering::AcqRel);
            }
            return HistoricalDispositionAdmission::Unavailable;
        }
        let _ = recorder.status.disposition_overflow[kind.index()].fetch_update(
            Ordering::AcqRel,
            Ordering::Acquire,
            |value| Some(value.saturating_add(count)),
        );
        HistoricalDispositionAdmission::Overflowed
    }

    pub fn try_record_historical_disposition(
        &self,
        disposition: HistoricalOpenInterestDisposition,
    ) -> HistoricalDispositionAdmission {
        self.try_record_historical_disposition_accounted(disposition)
            .admission
    }
}
