//! Capture eligibility is independent of frequently published diagnostics.
use super::super::open_interest_audit::{
    CaptureBinding, CaptureBindingAuthority, CaptureBindingFailureReason as Reason,
};
use crate::evidence_pipeline_worker::{CaptureControlError as ControlError, RecorderCaptureLink};
use v2_runtime_core::SharedSettingsSnapshot;

pub(super) fn capture_binding(
    settings: &SharedSettingsSnapshot,
    base_status: Option<&RecorderCaptureLink>,
    authority: &CaptureBindingAuthority,
) -> CaptureBinding {
    let Some(control) = base_status else {
        return CaptureBinding::unbound_with_reason(Reason::BaseStatusMissing);
    };
    match control.with_ready(settings, |view| {
        authority.bind_exact(view.capture_id.as_str())
    }) {
        Ok(binding) => binding,
        Err(error) => CaptureBinding::unbound_with_reason(match error {
            ControlError::Unavailable => Reason::BaseControlUnavailable,
            ControlError::IdentityMismatch => Reason::BaseStatusIdentityInvalid,
            ControlError::Contended => Reason::BaseControlContended,
            ControlError::MetadataPoisoned => Reason::BaseStatusPoisoned,
            ControlError::ControlPoisoned => Reason::BaseControlPoisoned,
        }),
    }
}

#[cfg(test)]
mod failure_spec;
