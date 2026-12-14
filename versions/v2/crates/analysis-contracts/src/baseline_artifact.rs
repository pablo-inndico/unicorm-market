//! Artifact data and explicit load authority, independent of codecs/filesystems.
use crate::{AdmissionIdentity, InputReason, ModelIdentity, ModelManifest};
use v2_runtime_core::{
    BasisPoints, MeasurementUnit, SessionState, SharedSettingsSnapshot, UnixMicros,
};
pub type ModelCoefficient = f64;
pub const MAX_CALIBRATION_RESIDUALS: usize = 4096;
pub const MAX_ARTIFACT_BYTES: usize = 262144;
pub const ANALYSIS_TOTAL_BYTES: usize = 8 * 1024 * 1024;
/// Semantic SHA256 content identity; file bytes/JSON whitespace are not authority.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ArtifactDigest(pub [u8; 32]);
impl ArtifactDigest {
    pub fn hex(self) -> String {
        self.0.iter().map(|b| format!("{b:02x}")).collect()
    }
    pub fn from_hex(s: &str) -> Option<Self> {
        if s.len() != 64
            || !s
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        {
            return None;
        }
        let mut bytes = [0; 32];
        for (k, v) in bytes.iter_mut().enumerate() {
            *v = u8::from_str_radix(&s[k * 2..k * 2 + 2], 16).ok()?;
        }
        Some(Self(bytes))
    }
}
/// Immutable once prepared. Admission is intentionally NOT accepted from this payload.
#[derive(Clone, Debug)]
pub struct BaselineArtifact {
    pub schema_version: u16,
    pub measurement_schema_version: u32,
    pub target_unit: MeasurementUnit,
    /// Source version is a human label; prepared version appends @semantic-SHA256.
    pub manifest: ModelManifest,
    pub fit_started_us: UnixMicros,
    pub calibration_started_us: UnixMicros,
    pub dataset_id: String,
    pub fit_run_id: String,
    pub calibration_run_id: String,
    pub valid_from_us: UnixMicros,
    pub valid_until_us: UnixMicros,
    pub intercept_bps: BasisPoints,
    pub coefficients: Vec<ModelCoefficient>,
    pub ordered_residuals_bps: Vec<BasisPoints>,
    pub minimum_calibration_samples: usize,
    pub calibrated_fit: ArtifactDigest,
}
/// Supplied by the CLOSED-session owner, never derived from an untrusted file.
#[derive(Clone, Debug)]
pub struct ArtifactLoadRequest {
    pub settings: SharedSettingsSnapshot,
    pub expected: ModelIdentity,
    pub content_digest: ArtifactDigest,
    pub admission: Option<AdmissionIdentity>,
    pub as_of_us: UnixMicros,
    pub session_state: SessionState,
    /// Remaining bytes of the SAME total analysis budget, after other owners.
    pub available_bytes: usize,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ArtifactError {
    Contract(InputReason),
    DigestMismatch,
    Malformed,
    SessionOpen,
    Busy,
    TimedOut,
    Cancelled,
    Consumed,
    Io,
    UnsupportedFile,
    WorkerFailed,
}
impl From<InputReason> for ArtifactError {
    fn from(r: InputReason) -> Self {
        Self::Contract(r)
    }
}
