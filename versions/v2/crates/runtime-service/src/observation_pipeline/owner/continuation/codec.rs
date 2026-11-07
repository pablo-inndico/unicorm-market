//! One complete actual role -> concrete candidate file. No capture-ID authority:
//! ParentCaptureHeader has no BaseCaptureRunId; child admission must bind it.
use super::ParentCaptureHeader;
use crate::observation_pipeline::shell_state::codec::EncodeRequest;
use std::sync::Arc;
use v2_market_dataset::continuation::{CandidateFrameKind as Kind, CandidateWriter};

/// Child-side operation over the sealed header and the same full Settings.
/// Scratch and writer frame are DISTINCT bounded buffers and both need charging.
pub(in crate::observation_pipeline) struct StateFrameRequest<'a> {
    pub header: &'a ParentCaptureHeader,
    pub kind: Kind,
    pub writer: &'a mut CandidateWriter,
    pub scratch: &'a mut [u8],
}
struct InvalidateOnDrop<'a> {
    writer: &'a mut CandidateWriter,
    armed: bool,
}
impl Drop for InvalidateOnDrop<'_> {
    fn drop(&mut self) {
        if self.armed {
            self.writer.invalidate();
        }
    }
}
impl TryFrom<StateFrameRequest<'_>> for () {
    type Error = String;
    fn try_from(request: StateFrameRequest<'_>) -> Result<Self, String> {
        append_observed(request, || {})
    }
}
fn append_observed(
    request: StateFrameRequest<'_>,
    before_append: impl FnOnce(),
) -> Result<(), String> {
    let StateFrameRequest {
        header,
        kind,
        writer,
        scratch,
    } = request;
    // Arm before context checks, codecs, hooks or append. Err/unwind poisons.
    let mut guard = InvalidateOnDrop {
        writer,
        armed: true,
    };
    let scope = guard.writer.scope();
    let rows = header.rpi.domain.map_or(0, |h| h.retained_samples);
    if scope.fence != header.fence
        || scope.admitted_at_us != header.admitted_at_us
        || usize::try_from(scope.expected_rpi_rows).ok() != Some(rows)
        || !Arc::ptr_eq(guard.writer.settings(), &header.settings)
    {
        return Err("candidate writer does not match actual parent context".into());
    }
    let n = match kind {
        Kind::OpenInterestState => usize::try_from(EncodeRequest {
            state: &header.open_interest,
            settings: &header.settings,
            cut: header.admitted_at_us,
            buffer: scratch,
        }),
        Kind::ReferenceState => usize::try_from(EncodeRequest {
            state: &header.reference,
            settings: &header.settings,
            cut: header.admitted_at_us,
            buffer: scratch,
        }),
        Kind::FamilyAdmissionState => usize::try_from(EncodeRequest {
            state: &header.families,
            settings: &header.settings,
            cut: header.admitted_at_us,
            buffer: scratch,
        }),
        Kind::ExecutedRpiState => usize::try_from(EncodeRequest {
            state: &header.rpi,
            settings: &header.settings,
            cut: header.admitted_at_us,
            buffer: scratch,
        }),
        _ => return Err("parent state adapter accepts only complete role frames".into()),
    }
    .map_err(|error| error.to_string())?;
    before_append();
    guard.writer.append_state(kind, &scratch[..n])?;
    guard.armed = false;
    Ok(())
}
#[cfg(test)]
#[path = "codec_spec.rs"]
mod spec;
