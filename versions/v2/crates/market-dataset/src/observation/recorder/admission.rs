use std::sync::{Arc, atomic::Ordering, mpsc::TrySendError};

use v2_market_observation::{MetricSnapshot, ObservationFamily, TypedObservation};
use v2_runtime_core::SharedSettingsSnapshot;

use super::ObservationRecorderSet;
mod liquidation;
mod positioning;
mod top_account;
mod top_position;
pub(super) use liquidation::prepare_liquidation_status;
mod reservation;
use reservation::Reservation;
#[cfg(test)]
mod admission_spec;
use crate::observation::{
    ObservationAdmission, ObservationLossCause, ObservationRecord, ObservationRecorderLifecycle,
    RecorderMessage, ReferenceRecordContext, record::encoded_record_len,
};

impl ObservationRecorderSet {
    pub fn try_record(
        &self,
        observation: TypedObservation,
        settings: SharedSettingsSnapshot,
    ) -> ObservationAdmission {
        self.try_record_with_metrics_lazy(observation, settings, || Box::new([]))
    }

    pub fn try_record_with_metrics(
        &self,
        observation: TypedObservation,
        metrics: Box<[MetricSnapshot]>,
        settings: SharedSettingsSnapshot,
    ) -> ObservationAdmission {
        self.try_record_with_metrics_lazy(observation, settings, move || metrics)
    }

    /// Reserves ordinary item capacity before materializing derived metrics.
    /// OI identified by either header or payload is fully validated first.
    pub fn try_record_with_metrics_lazy(
        &self,
        observation: TypedObservation,
        settings: SharedSettingsSnapshot,
        metrics: impl FnOnce() -> Box<[MetricSnapshot]>,
    ) -> ObservationAdmission {
        self.try_record_with_context_lazy(observation, settings, None, metrics)
    }

    /// Ordinary rows reserve an item before materializing lazy metrics.
    /// OI identified by either header or payload is fully validated first.
    /// All rows are validated and byte-reserved before non-blocking send.
    pub fn try_record_with_context_lazy(
        &self,
        observation: TypedObservation,
        settings: SharedSettingsSnapshot,
        reference: Option<ReferenceRecordContext>,
        metrics: impl FnOnce() -> Box<[MetricSnapshot]>,
    ) -> ObservationAdmission {
        self.try_record_with_input_context_lazy(observation, settings, reference, || None, metrics)
    }

    /// Materializes portable context only after ordinary item reservation.
    pub fn try_record_with_input_context_lazy(
        &self,
        observation: TypedObservation,
        settings: SharedSettingsSnapshot,
        reference: Option<ReferenceRecordContext>,
        input: impl FnOnce() -> Option<crate::RecordedInputContext>,
        metrics: impl FnOnce() -> Box<[MetricSnapshot]>,
    ) -> ObservationAdmission {
        if !Arc::ptr_eq(&settings, &self.settings)
            || observation.header.sample.source.settings_revision != settings.revision()
            || observation.header.sample.source.settings_fingerprint != settings.fingerprint()
        {
            return ObservationAdmission::StaleSettings;
        }
        let recorder = &self.families[usize::from(observation.header.family.code() - 1)];
        let Ok(lifecycle) = recorder.lifecycle.try_read() else {
            return ObservationAdmission::Unavailable;
        };
        let Some(sender) = &lifecycle.sender else {
            return ObservationAdmission::Unavailable;
        };
        if recorder.status.lifecycle() != ObservationRecorderLifecycle::Running {
            return ObservationAdmission::Unavailable;
        }
        let oi =
            matches!(
                observation.header.family,
                ObservationFamily::CurrentOpenInterest | ObservationFamily::HistoricalOpenInterest
            ) || crate::observation::open_interest::payload_requires_context(observation.payload);
        let reservation = if oi {
            None
        } else {
            let Some(reservation) = Reservation::item(&recorder.status) else {
                recorder
                    .status
                    .lose(observation, ObservationLossCause::IngressFull);
                return ObservationAdmission::Full;
            };
            Some(reservation)
        };
        let mut record =
            ObservationRecord::with_metrics_and_reference(observation, metrics(), reference);
        record.input_context = input().map(Box::new);
        let charged_bytes = match encoded_record_len(&record) {
            Ok(value) => value,
            Err(reason) => {
                drop(reservation);
                recorder.status.error(reason);
                return ObservationAdmission::Unavailable;
            }
        };
        let mut reservation = match reservation.or_else(|| Reservation::item(&recorder.status)) {
            Some(reservation) => reservation,
            None => {
                recorder
                    .status
                    .lose(observation, ObservationLossCause::IngressFull);
                return ObservationAdmission::Full;
            }
        };
        if !reservation.reserve_bytes(charged_bytes) {
            drop(reservation);
            recorder
                .status
                .lose(observation, ObservationLossCause::IngressFull);
            return ObservationAdmission::Full;
        }
        admit(
            sender,
            &recorder.status,
            RecorderMessage {
                record,
                settings,
                charged_bytes,
                historical_ticket_id: None,
            },
            reservation,
        )
    }
}

fn admit(
    sender: &std::sync::mpsc::SyncSender<RecorderMessage>,
    status: &crate::observation::RecorderStatus,
    message: RecorderMessage,
    reservation: Reservation<'_>,
) -> ObservationAdmission {
    let reserved_depth = reservation.item_depth;
    let reserved_bytes = reservation.byte_depth;
    match sender.try_send(message) {
        Ok(()) => {
            // The worker may already have consumed its counters. Disarm only.
            reservation.commit();
            status
                .high_water
                .fetch_max(reserved_depth, Ordering::Relaxed);
            status
                .byte_high_water
                .fetch_max(reserved_bytes, Ordering::Relaxed);
            ObservationAdmission::Accepted
        }
        Err(TrySendError::Full(message)) => {
            drop(reservation);
            reject(status, message, ObservationAdmission::Full)
        }
        Err(TrySendError::Disconnected(message)) => {
            drop(reservation);
            reject(status, message, ObservationAdmission::Unavailable)
        }
    }
}

fn reject(
    status: &crate::observation::RecorderStatus,
    message: RecorderMessage,
    outcome: ObservationAdmission,
) -> ObservationAdmission {
    status.lose(
        message.record.observation,
        if outcome == ObservationAdmission::Full {
            ObservationLossCause::IngressFull
        } else {
            ObservationLossCause::IngressDisconnected
        },
    );
    outcome
}
