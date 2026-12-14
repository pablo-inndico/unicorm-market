#[cfg(test)]
use super::RecorderPublication;
use super::{SCHEMA, State};
#[cfg(test)]
use std::sync::Mutex;
use std::sync::{Arc, RwLock, TryLockError};
use v2_market_dataset::{BaseCaptureRunId, DatasetRecorderStatus};
use v2_runtime_core::SharedSettingsSnapshot;
#[derive(Clone)]
pub(crate) struct RecorderCaptureLink {
    pub(super) metadata: Arc<RwLock<DatasetRecorderStatus>>,
    pub(super) state: Arc<RwLock<State>>,
    #[cfg(test)]
    pub(super) _fixture_owner: Option<Arc<Mutex<RecorderPublication>>>,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum CaptureControlError {
    Unavailable,
    IdentityMismatch,
    Contended,
    MetadataPoisoned,
    ControlPoisoned,
}
pub(crate) struct CaptureControlView<'a> {
    pub(crate) settings: &'a SharedSettingsSnapshot,
    pub(crate) capture_id: &'a BaseCaptureRunId,
}
impl RecorderCaptureLink {
    pub(crate) fn metadata(&self) -> Arc<RwLock<DatasetRecorderStatus>> {
        self.metadata.clone()
    }
    /// The callback may only register the exact epoch. No borrowed identity escapes.
    pub(crate) fn with_ready<T>(
        &self,
        settings: &SharedSettingsSnapshot,
        register: impl FnOnce(CaptureControlView<'_>) -> T,
    ) -> Result<T, CaptureControlError> {
        if self.metadata.is_poisoned() {
            return Err(CaptureControlError::MetadataPoisoned);
        }
        let state = self.state.try_read().map_err(|e| match e {
            TryLockError::WouldBlock => CaptureControlError::Contended,
            TryLockError::Poisoned(_) => CaptureControlError::ControlPoisoned,
        })?;
        if state.schema != SCHEMA || state.exhausted || state.revision == 0 {
            return Err(CaptureControlError::Unavailable);
        }
        let ready = state
            .ready
            .as_ref()
            .ok_or(CaptureControlError::Unavailable)?;
        let view = CaptureControlView {
            settings: &ready.settings,
            capture_id: &ready.id,
        };
        if !Arc::ptr_eq(settings, view.settings) {
            return Err(CaptureControlError::IdentityMismatch);
        }
        let selected = register(view);
        if self.metadata.is_poisoned() {
            drop(selected);
            return Err(CaptureControlError::MetadataPoisoned);
        }
        Ok(selected)
    }
}
