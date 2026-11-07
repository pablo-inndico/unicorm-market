use super::{Reservation, admit};
use crate::observation::{
    LiquidationRecordContext, ObservationAdmission, ObservationLossCause, ObservationRecord,
    ObservationRecorderLifecycle, ObservationRecorderSet, RecorderMessage,
    record::encoded_record_len,
};
use std::sync::Arc;
use v2_market_observation::{
    MarketFamily, ObservationFamily, ObservationPayload, SourceRoute, TypedObservation, VenueId,
};
use v2_runtime_core::SharedSettingsSnapshot;

const FAMILY: ObservationFamily = ObservationFamily::ForcedLiquidation;
/// Initialize native lazy mutex backing before the source status can escape.
pub(in crate::observation::recorder) fn prepare_liquidation_status(
    status: &crate::observation::RecorderStatus,
) {
    drop(
        status
            .losses
            .try_lock()
            .expect("fresh liquidation loss lock"),
    );
    drop(
        status
            .full_capture_losses
            .try_lock()
            .expect("fresh liquidation loss shadow lock"),
    );
}
struct Attempt<'a> {
    recorder: &'a ObservationRecorderSet,
    failed: bool,
}
impl Drop for Attempt<'_> {
    fn drop(&mut self) {
        if self.failed {
            self.recorder.mark_accounting_failed(FAMILY);
        }
    }
}

impl ObservationRecorderSet {
    /// Reserve item capacity before materializing an optional liquidation context.
    /// All writes retain the complete original Settings Arc and bound capture.
    pub fn try_record_liquidation_lazy(
        &self,
        observation: TypedObservation,
        settings: SharedSettingsSnapshot,
        context: impl FnOnce() -> LiquidationRecordContext,
    ) -> ObservationAdmission {
        let h = observation.header;
        let source = h.sample.source;
        if !Arc::ptr_eq(&settings, &self.settings)
            || source.settings_revision != settings.revision()
            || source.settings_fingerprint != settings.fingerprint()
        {
            return ObservationAdmission::StaleSettings;
        }
        if h.family != FAMILY
            || observation.payload.family() != FAMILY
            || h.data_class != observation.payload.data_class()
            || source.venue != VenueId::Binance
            || source.market_family != MarketFamily::UsdM
            || source.route != SourceRoute::ForcedLiquidation
            || source.pair.as_str() != settings.pair().as_str()
            || (source.source_generation == 0
                && !matches!(
                    observation.payload,
                    ObservationPayload::LiquidationAssessment { .. }
                ))
        {
            return ObservationAdmission::Unavailable;
        }
        let mut attempt = Attempt {
            recorder: self,
            failed: true,
        };
        let recorder = &self.families[usize::from(FAMILY.code() - 1)];
        let Ok(lifecycle) = recorder.lifecycle.try_read() else {
            return ObservationAdmission::Unavailable;
        };
        let Some(sender) = &lifecycle.sender else {
            return ObservationAdmission::Unavailable;
        };
        if recorder.status.lifecycle() != ObservationRecorderLifecycle::Running {
            return ObservationAdmission::Unavailable;
        }
        let Some(mut reservation) = Reservation::item(&recorder.status) else {
            recorder
                .status
                .lose(observation, ObservationLossCause::IngressFull);
            return ObservationAdmission::Full;
        };
        let record = ObservationRecord::with_liquidation(observation, context());
        let charged_bytes = match encoded_record_len(&record) {
            Ok(bytes) => bytes,
            Err(reason) => {
                recorder.status.error(reason);
                return ObservationAdmission::Unavailable;
            }
        };
        if !reservation.reserve_bytes(charged_bytes) {
            recorder
                .status
                .lose(observation, ObservationLossCause::IngressFull);
            return ObservationAdmission::Full;
        }
        let outcome = admit(
            sender,
            &recorder.status,
            RecorderMessage {
                record,
                settings,
                charged_bytes,
                historical_ticket_id: None,
            },
            reservation,
        );
        attempt.failed = outcome != ObservationAdmission::Accepted;
        outcome
    }
}

#[cfg(test)]
#[path = "liquidation_spec.rs"]
mod spec;
