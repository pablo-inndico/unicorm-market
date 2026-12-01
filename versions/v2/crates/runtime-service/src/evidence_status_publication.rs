//! Preserve exact recorder status while isolating public-cache publication.
use super::context::Publication;
use v2_market_dataset::{AsyncDatasetRecorder, DatasetRecorderStatus};
use v2_runtime_core::SharedSettingsSnapshot;

pub(super) fn publish_status(recorder: &Option<AsyncDatasetRecorder>, status: &Publication) {
    #[cfg(feature = "roadmap-5e")]
    if status.has_preparation_failure() {
        return;
    }
    if let Some(recorder) = recorder {
        #[cfg(feature = "roadmap-5e")]
        let settings = recorder.settings_snapshot();
        #[cfg(not(feature = "roadmap-5e"))]
        let settings = None;
        publish_collected(status, settings, || recorder.status());
    } else {
        #[cfg(feature = "roadmap-5e")]
        status.revoke();
    }
}

fn publish_collected(
    status: &Publication,
    _native: Option<SharedSettingsSnapshot>,
    collect: impl FnOnce() -> DatasetRecorderStatus,
) {
    if status.is_poisoned() {
        #[cfg(feature = "roadmap-5e")]
        status.revoke();
        return;
    }
    let snapshot = match std::panic::catch_unwind(std::panic::AssertUnwindSafe(collect)) {
        Ok(snapshot) => snapshot,
        Err(payload) => {
            #[cfg(feature = "roadmap-5e")]
            status.revoke();
            let reason = "native recorder status collection panicked".to_owned();
            let retired = match status.write() {
                Ok(mut published) => {
                    published.manifest_complete = false;
                    published.last_error.replace(reason)
                }
                Err(poison) => {
                    drop(poison);
                    None
                }
            };
            drop(retired);
            std::panic::resume_unwind(payload);
        }
    };
    #[cfg(feature = "roadmap-5e")]
    status.publish(_native, snapshot);
    #[cfg(not(feature = "roadmap-5e"))]
    {
        let retired = match status.write() {
            Ok(mut published) => std::mem::replace(&mut *published, snapshot),
            Err(poison) => {
                drop(poison);
                return;
            }
        };
        // The public guard has ended before the retired snapshot is destroyed.
        drop(retired);
    }
}

#[cfg(test)]
#[path = "evidence_status_publication_spec.rs"]
mod spec;

#[cfg(feature = "roadmap-5e")]
#[path = "recorder_publication.rs"]
pub(crate) mod capture_control;
