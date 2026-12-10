use std::sync::{Arc, atomic::Ordering, mpsc::TrySendError};

use v2_market_observation::{MetricSnapshot, TypedObservation};
use v2_runtime_core::SharedSettingsSnapshot;

use super::OpenInterestRecordContext;
use crate::observation::{
    ObservationAdmission, ObservationLossCause, ObservationRecord, ObservationRecorderLifecycle,
    ObservationRecorderSet, RecorderMessage, record, recorder,
};

impl ObservationRecorderSet {
    /// Admits one current-OI row with its exact causal reducer context.
    pub fn try_record_open_interest(
        &self,
        observation: TypedObservation,
        metrics: Box<[MetricSnapshot]>,
        context: OpenInterestRecordContext,
        settings: SharedSettingsSnapshot,
    ) -> ObservationAdmission {
        self.try_record_open_interest_with_input_context(
            observation,
            metrics,
            context,
            settings,
            None,
        )
    }

    /// Preserves original point metadata and charges its full encoded envelope.
    pub fn try_record_open_interest_with_input_context(
        &self,
        observation: TypedObservation,
        metrics: Box<[MetricSnapshot]>,
        context: OpenInterestRecordContext,
        settings: SharedSettingsSnapshot,
        input: Option<crate::RecordedInputContext>,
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
        let mut record = ObservationRecord::with_open_interest(observation, metrics, context);
        record.input_context = input.map(Box::new);
        let charged_bytes = match record::encoded_record_len(&record) {
            Ok(value) => value,
            Err(reason) => {
                recorder.status.error(reason);
                return ObservationAdmission::Unavailable;
            }
        };
        let historical_ticket = if observation.header.family
            == v2_market_observation::ObservationFamily::HistoricalOpenInterest
        {
            match recorder.status.reserve_historical_ticket(observation) {
                Some(ticket) => Some(ticket),
                None => {
                    recorder
                        .status
                        .lose(observation, ObservationLossCause::RecorderSaturated);
                    return ObservationAdmission::Full;
                }
            }
        } else {
            None
        };
        let reserved_depth =
            match recorder
                .status
                .depth
                .fetch_update(Ordering::AcqRel, Ordering::Relaxed, |depth| {
                    (depth < recorder.status.capacity).then_some(depth + 1)
                }) {
                Ok(previous) => previous + 1,
                Err(_) => {
                    recorder
                        .status
                        .lose(observation, ObservationLossCause::RecorderSaturated);
                    return ObservationAdmission::Full;
                }
            };
        let reserved_bytes =
            match recorder
                .status
                .bytes
                .fetch_update(Ordering::AcqRel, Ordering::Relaxed, |bytes| {
                    bytes
                        .checked_add(charged_bytes)
                        .filter(|next| *next <= recorder.status.byte_capacity)
                }) {
                Ok(previous) => previous + charged_bytes,
                Err(_) => {
                    recorder.status.depth.fetch_sub(1, Ordering::Relaxed);
                    recorder
                        .status
                        .lose(record.observation, ObservationLossCause::RecorderSaturated);
                    return ObservationAdmission::Full;
                }
            };
        let message = RecorderMessage {
            record,
            settings,
            charged_bytes,
            historical_ticket_id: historical_ticket.as_ref().map(|ticket| ticket.id()),
        };
        match sender.try_send(message) {
            Ok(()) => {
                if let Some(ticket) = historical_ticket {
                    ticket.commit();
                }
                recorder
                    .status
                    .high_water
                    .fetch_max(reserved_depth, Ordering::Relaxed);
                recorder
                    .status
                    .byte_high_water
                    .fetch_max(reserved_bytes, Ordering::Relaxed);
                ObservationAdmission::Accepted
            }
            Err(TrySendError::Full(message)) => {
                drop(historical_ticket);
                reject(recorder, message, ObservationAdmission::Full)
            }
            Err(TrySendError::Disconnected(message)) => {
                drop(historical_ticket);
                reject(recorder, message, ObservationAdmission::Unavailable)
            }
        }
    }
}

fn reject(
    recorder: &recorder::FamilyRecorder,
    message: RecorderMessage,
    outcome: ObservationAdmission,
) -> ObservationAdmission {
    recorder.status.depth.fetch_sub(1, Ordering::Relaxed);
    recorder
        .status
        .bytes
        .fetch_sub(message.charged_bytes, Ordering::Relaxed);
    recorder.status.lose(
        message.record.observation,
        if outcome == ObservationAdmission::Full {
            ObservationLossCause::RecorderSaturated
        } else {
            ObservationLossCause::RecorderUnavailable
        },
    );
    outcome
}
