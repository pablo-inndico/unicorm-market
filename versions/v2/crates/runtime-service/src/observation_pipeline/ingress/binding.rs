use std::sync::{Arc, RwLock};

use v2_market_dataset::DatasetRecorderStatus;
use v2_runtime_core::SharedSettingsSnapshot;

use super::super::open_interest_audit::{CaptureBinding, CaptureBindingAuthority};

pub(super) fn capture_binding(
    settings: &SharedSettingsSnapshot,
    base_status: Option<&Arc<RwLock<DatasetRecorderStatus>>>,
    authority: &CaptureBindingAuthority,
) -> CaptureBinding {
    let Some(status) = base_status.and_then(|status| status.try_read().ok()) else {
        return CaptureBinding::unbound();
    };
    if status.source_revision != settings.revision()
        || status.source_fingerprint != settings.fingerprint()
        || status.capture_run_id.is_empty()
        || status.last_error.is_some()
    {
        return CaptureBinding::unbound();
    }
    authority.bind_exact(&status.capture_run_id)
}
