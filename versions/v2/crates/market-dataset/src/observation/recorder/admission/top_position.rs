//! F3-specific lazy context admission; other families keep their existing ports.
use super::{Reservation, admit};
use crate::observation::{
    ObservationAdmission, ObservationLossCause, ObservationRecord, ObservationRecorderLifecycle,
    ObservationRecorderSet, RecorderMessage, TopTraderPositionRecordContext,
    record::encoded_record_len,
};
use std::sync::Arc;
use v2_market_observation::{
    MetricSnapshot, ObservationFamily, ObservationPayload, TypedObservation,
};
use v2_runtime_core::SharedSettingsSnapshot;
const FAMILY: ObservationFamily = ObservationFamily::TopTraderPositionRatio;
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
    /// Reserve item and conservative16KiB bytes before building optional context.
    /// None marks an unrepresentable order; attached captures must fail closed.
    pub fn try_record_top_position_lazy(
        &self,
        observation: TypedObservation,
        settings: SharedSettingsSnapshot,
        assessment: impl FnOnce() -> Option<(MetricSnapshot, TopTraderPositionRecordContext)>,
    ) -> ObservationAdmission {
        let h = observation.header;
        let source = h.sample.source;
        if !Arc::ptr_eq(&settings, &self.settings)
            || source.settings_revision != settings.revision()
            || source.settings_fingerprint != settings.fingerprint()
        {
            return ObservationAdmission::StaleSettings;
        }
        let valid = match observation.payload {
            ObservationPayload::TopTraderPositionRatioDetails(v) => v.matches_header(&h),
            ObservationPayload::TopTraderPositionQuality(v) => v.matches_header(&h),
            _ => false,
        };
        if !valid
            || settings.schema_version() < 9
            || !settings
                .candidate()
                .observation_policy
                .top_trader_position_ratio_sampler
            || source.pair.as_str() != settings.pair().as_str()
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
        // Conservative fixed charge avoids constructing context or allocating before
        // byte admission. The worker releases this SAME retained charge.
        let charged_bytes = crate::observation::MAX_OBSERVATION_RECORD_BYTES;
        if !reservation.reserve_bytes(charged_bytes) {
            recorder
                .status
                .lose(observation, ObservationLossCause::IngressFull);
            return ObservationAdmission::Full;
        }
        let Some((metric, context)) = assessment() else {
            return ObservationAdmission::Unavailable;
        };
        let record = ObservationRecord::with_top_position(observation, metric, context);
        match encoded_record_len(&record) {
            Ok(bytes) if bytes <= charged_bytes => {}
            Ok(_) => return ObservationAdmission::Unavailable,
            Err(reason) => {
                recorder.status.error(reason);
                return ObservationAdmission::Unavailable;
            }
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
#[path = "top_position_spec.rs"]
mod spec;
