//! Strict bounded artifact codec. No I/O, self-admission, fallback or training.
use crate::wire::{Body, Envelope};
use std::sync::Arc;
use v2_analysis_contracts::*;
use v2_market_analysis::{PreparedBaseline, baseline_artifact_identity, prepare_baseline};
pub fn encode_artifact(artifact: &BaselineArtifact) -> Result<Vec<u8>, ArtifactError> {
    let (digest, _) = baseline_artifact_identity(artifact)?;
    let data = serde_json::to_vec(&Envelope {
        body: Body::from_native(artifact),
        content_sha256: digest.hex(),
    })
    .map_err(|_| ArtifactError::Malformed)?;
    if data.len() > MAX_ARTIFACT_BYTES {
        return Err(InputReason::Capacity.into());
    }
    Ok(data)
}
pub fn decode_artifact(
    data: &[u8],
    request: &ArtifactLoadRequest,
) -> Result<Arc<PreparedBaseline>, ArtifactError> {
    let retained = request.validate_boundary()?;
    if retained.saturating_add(crate::ARTIFACT_LOAD_RESERVE)
        > request.available_bytes.min(ANALYSIS_TOTAL_BYTES)
    {
        return Err(InputReason::Capacity.into());
    }
    if data.is_empty() {
        return Err(InputReason::MissingArtifact.into());
    }
    if data.len() > MAX_ARTIFACT_BYTES {
        return Err(InputReason::Capacity.into());
    }
    let envelope: Envelope = serde_json::from_slice(data).map_err(|_| ArtifactError::Malformed)?;
    let claimed =
        ArtifactDigest::from_hex(&envelope.content_sha256).ok_or(ArtifactError::Malformed)?;
    if claimed != request.content_digest {
        return Err(ArtifactError::DigestMismatch);
    }
    prepare_baseline(envelope.body.into_native()?, request)
}
