//! Constant-size request validation before any artifact worker or metadata clone.
use crate::*;
use std::mem::size_of;
use v2_runtime_core::{SessionState, SharedSettingsSnapshot};
fn identity(id: &ModelIdentity, s: &SharedSettingsSnapshot) -> Result<usize, ArtifactError> {
    if id.version.is_empty()
        || id.version.len() > 128
        || id.instrument.len() > 64
        || id.features.version.len() > 128
        || id.features.fields.len() > 6
    {
        return Err(InputReason::WrongModel.into());
    }
    id.features.validate(s)?;
    if id.kind != id.features.model {
        return Err(InputReason::WrongModel.into());
    }
    if id.horizon_us != s.candidate().operation_horizon_us {
        return Err(InputReason::WrongHorizon.into());
    }
    if id.instrument != s.pair().as_str()
        || id.venue != s.candidate().venue
        || id.market_type != s.candidate().market_type
    {
        return Err(InputReason::WrongSource.into());
    }
    Ok(id
        .version
        .capacity()
        .saturating_add(id.instrument.capacity())
        .saturating_add(id.features.version.capacity())
        .saturating_add(
            id.features
                .fields
                .capacity()
                .saturating_mul(size_of::<NativeMetricContract>()),
        ))
}
impl ArtifactLoadRequest {
    /// Includes retained metadata capacity and full Settings; no bytes are decoded here.
    pub fn validate_boundary(&self) -> Result<usize, ArtifactError> {
        if self.session_state != SessionState::Closed {
            return Err(ArtifactError::SessionOpen);
        }
        let mut bytes = size_of::<Self>()
            + self
                .settings
                .requested_allocation_bytes()
                .ok_or(InputReason::Capacity)?
            + 16;
        bytes = bytes.saturating_add(identity(&self.expected, &self.settings)?);
        if let Some(a) = &self.admission {
            if a.disposition == StudyDisposition::ProcedureAccepted {
                return Err(InputReason::NotAdmitted.into());
            }
            if a.report_id.is_empty() || a.report_id.len() > 256 || a.model != self.expected {
                return Err(InputReason::WrongModel.into());
            }
            bytes = bytes
                .saturating_add(a.report_id.capacity())
                .saturating_add(identity(&a.model, &self.settings)?);
        }
        if bytes.saturating_add(65536) > self.available_bytes.min(ANALYSIS_TOTAL_BYTES) {
            return Err(InputReason::Capacity.into());
        }
        Ok(bytes)
    }
}
