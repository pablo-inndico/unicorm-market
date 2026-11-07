use v2_market_dataset::{ObservationAdmission, ObservationRecorderSet};
use v2_runtime_core::SharedSettingsSnapshot;

use crate::observation_pipeline::reference_owner::ReferenceOwner;

/// Existing timer persistence path, invoked only while external admission is open.
pub(super) fn persist_reference_timer(
    reference: &mut ReferenceOwner,
    now_us: u64,
    recorder: Option<&ObservationRecorderSet>,
    settings: &SharedSettingsSnapshot,
) {
    match reference.on_timer(now_us) {
        Ok(Some(update)) => {
            if let Some(recorder) = recorder {
                let outcome = recorder.try_record_with_context_lazy(
                    update.observation,
                    settings.clone(),
                    Some(update.context),
                    || Box::new([]),
                );
                debug_assert!(matches!(
                    outcome,
                    ObservationAdmission::Accepted
                        | ObservationAdmission::Full
                        | ObservationAdmission::Disconnected
                        | ObservationAdmission::Unavailable
                ));
            }
        }
        Ok(None) => {}
        Err(error) => debug_assert!(false, "reference timer rejected: {error:?}"),
    }
}
