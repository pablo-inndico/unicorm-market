//! F1-specific lazy context admission; other families keep their existing ports.
use super::{Reservation, admit};
use crate::observation::{
    GlobalAccountRecordContext, ObservationAdmission, ObservationLossCause, ObservationRecord,
    ObservationRecorderLifecycle, ObservationRecorderSet, RecorderMessage,
    record::encoded_record_len,
};
use std::sync::Arc;
use v2_market_observation::{
    MetricSnapshot, ObservationFamily, ObservationPayload, TypedObservation,
};
use v2_runtime_core::SharedSettingsSnapshot;
const FAMILY: ObservationFamily = ObservationFamily::GlobalAccountRatio;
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
    /// Reserve capacity before building an optional processing-order context.
    /// None marks an unrepresentable order; attached captures must fail closed.
    pub fn try_record_global_account_lazy(
        &self,
        observation: TypedObservation,
        settings: SharedSettingsSnapshot,
        assessment: impl FnOnce() -> Option<(MetricSnapshot, GlobalAccountRecordContext)>,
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
            ObservationPayload::GlobalAccountRatioDetails(v) => v.matches_header(&h),
            ObservationPayload::GlobalAccountQuality(v) => v.matches_header(&h),
            _ => false,
        };
        if !valid
            || settings.schema_version() < 9
            || !settings
                .candidate()
                .observation_policy
                .global_account_ratio_sampler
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
        let Some((metric, context)) = assessment() else {
            return ObservationAdmission::Unavailable;
        };
        let record = ObservationRecord::with_global_account(observation, metric, context);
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
#[path = "positioning_spec.rs"]
mod spec;
