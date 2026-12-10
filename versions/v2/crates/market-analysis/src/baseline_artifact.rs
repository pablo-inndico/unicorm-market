//! Bounded immutable preparation. No fitting, sorting, I/O or runtime selection.
use std::sync::Arc;
use v2_analysis_contracts::*;
use v2_runtime_core::{MeasurementUnit, SharedSettingsSnapshot};
mod hash;
mod memory;
pub use hash::{baseline_artifact_identity, baseline_fit_digest};
const PREPARE_RESERVE: usize = 65536;
#[derive(Debug)]
pub struct PreparedBaseline {
    settings: SharedSettingsSnapshot,
    artifact: BaselineArtifact,
    manifest: ModelManifest,
    offsets: [v2_runtime_core::BasisPoints; 3],
    budget: usize,
    digest: ArtifactDigest,
    sampled_procedure: bool,
}
impl PreparedBaseline {
    pub(crate) fn admits_sampled_population(&self) -> bool {
        self.sampled_procedure
    }
    pub fn settings(&self) -> &SharedSettingsSnapshot {
        &self.settings
    }
    pub fn manifest(&self) -> &ModelManifest {
        &self.manifest
    }
    pub fn artifact(&self) -> &BaselineArtifact {
        &self.artifact
    }
    pub fn digest(&self) -> ArtifactDigest {
        self.digest
    }
    pub(crate) fn offsets(&self) -> [v2_runtime_core::BasisPoints; 3] {
        self.offsets
    }
    pub(crate) fn budget(&self) -> usize {
        self.budget
    }
    pub fn validate_at(
        &self,
        settings: &SharedSettingsSnapshot,
        at: u64,
    ) -> Result<(), InputReason> {
        if !Arc::ptr_eq(settings, &self.settings) {
            return Err(InputReason::ForeignSettings);
        }
        self.manifest.validate(settings, at)?;
        if at < self.artifact.valid_from_us {
            return Err(InputReason::FutureInput);
        }
        if at > self.artifact.valid_until_us {
            return Err(InputReason::Stale);
        }
        Ok(())
    }
}
fn bounds(a: &BaselineArtifact) -> Result<(), ArtifactError> {
    if a.coefficients.len() > 6
        || a.manifest.identity.features.fields.len() > 6
        || a.ordered_residuals_bps.len() > MAX_CALIBRATION_RESIDUALS
    {
        return Err(InputReason::Capacity.into());
    }
    let id = &a.manifest.identity;
    if id.version.is_empty()
        || id.version.len() > 60
        || id.version.contains('@')
        || id.instrument.len() > 64
        || id.features.version.len() > 128
        || [&a.dataset_id, &a.fit_run_id, &a.calibration_run_id]
            .iter()
            .any(|s| s.is_empty() || s.len() > 128)
    {
        return Err(InputReason::WrongModel.into());
    }
    if id
        .features
        .fields
        .iter()
        .any(|f| f.definition_version.len() > 128)
    {
        return Err(InputReason::WrongDefinition.into());
    }
    if a.manifest.admission.is_some() {
        return Err(InputReason::WrongModel.into());
    }
    if !a.intercept_bps.is_finite()
        || a.coefficients
            .iter()
            .chain(&a.ordered_residuals_bps)
            .any(|v| !v.is_finite())
    {
        return Err(InputReason::NonFinite.into());
    }
    Ok(())
}
/// Preparation consumes one artifact at a CLOSED boundary; no live model switch exists.
pub fn prepare_baseline(
    a: BaselineArtifact,
    r: &ArtifactLoadRequest,
) -> Result<Arc<PreparedBaseline>, ArtifactError> {
    r.validate_boundary()?;
    prepare_checked(
        a,
        &PreparationContext {
            settings: &r.settings,
            expected: &r.expected,
            content_digest: r.content_digest,
            admission: r.admission.as_ref(),
            as_of_us: r.as_of_us,
            available_bytes: r.available_bytes,
        },
    )
}
struct PreparationContext<'a> {
    settings: &'a SharedSettingsSnapshot,
    expected: &'a ModelIdentity,
    content_digest: ArtifactDigest,
    admission: Option<&'a AdmissionIdentity>,
    as_of_us: u64,
    available_bytes: usize,
}
/// Internal report-derived capability only; external load requests reject this authority.
pub(crate) fn prepare_procedure_instance(
    a: BaselineArtifact,
    proof: &crate::ProcedureQualification,
    at: u64,
    available_bytes: usize,
) -> Result<Arc<PreparedBaseline>, ArtifactError> {
    proof.validate(proof.settings(), at)?;
    if !a
        .manifest
        .identity
        .version
        .starts_with("adaptive-ridge-v1-")
        || !a.fit_run_id.starts_with("adaptive-fixed-ridge1-")
        || !matches!(
            a.manifest.identity.kind,
            BaselineModel::B0 | BaselineModel::C1
        )
    {
        return Err(InputReason::WrongModel.into());
    }
    bounds(&a)?;
    let (content_digest, expected) = baseline_artifact_identity(&a)?;
    let admission = AdmissionIdentity {
        report_id: format!(
            "procedure:{}:{}",
            proof.protocol_version(),
            proof.digest().hex()
        ),
        model: expected.clone(),
        evaluated_through_us: proof.evaluated_through_us(),
        disposition: StudyDisposition::ProcedureAccepted,
    };
    let mut prepared = prepare_checked(
        a,
        &PreparationContext {
            settings: proof.settings(),
            expected: &expected,
            content_digest,
            admission: Some(&admission),
            as_of_us: at,
            available_bytes,
        },
    )?;
    Arc::get_mut(&mut prepared)
        .ok_or(InputReason::Capacity)?
        .sampled_procedure = matches!(
        proof.protocol_version(),
        SAMPLED_LIVE_STUDY_VERSION | CALENDAR_LIVE_STUDY_VERSION
    );
    Ok(prepared)
}
/// Pure internal research preparation, independent of external file/session authority.
/// Admission cannot be supplied or inherited through this path.
pub fn prepare_shadow_baseline(
    a: BaselineArtifact,
    settings: SharedSettingsSnapshot,
    at: u64,
    available_bytes: usize,
) -> Result<Arc<PreparedBaseline>, ArtifactError> {
    bounds(&a)?;
    let (digest, expected) = baseline_artifact_identity(&a)?;
    prepare_checked(
        a,
        &PreparationContext {
            settings: &settings,
            expected: &expected,
            content_digest: digest,
            admission: None,
            as_of_us: at,
            available_bytes,
        },
    )
}
fn prepare_checked(
    a: BaselineArtifact,
    r: &PreparationContext<'_>,
) -> Result<Arc<PreparedBaseline>, ArtifactError> {
    bounds(&a)?;
    if a.schema_version != 1
        || a.measurement_schema_version != v2_runtime_core::INTERNAL_MEASUREMENT_SCHEMA_VERSION
    {
        return Err(InputReason::UnsupportedSchema.into());
    }
    if a.target_unit != MeasurementUnit::BasisPoints {
        return Err(InputReason::WrongUnit.into());
    }
    let (digest, id) = baseline_artifact_identity(&a)?;
    if digest != r.content_digest {
        return Err(ArtifactError::DigestMismatch);
    }
    if id != *r.expected {
        return Err(InputReason::WrongModel.into());
    }
    if a.calibrated_fit != baseline_fit_digest(&a)? {
        return Err(InputReason::WrongModel.into());
    }
    a.manifest.validate(r.settings, r.as_of_us)?;
    if a.coefficients.len() != id.kind.scalar_count()
        || (id.kind == BaselineModel::B0 && a.intercept_bps != 0.)
    {
        return Err(InputReason::WrongModel.into());
    }
    if a.fit_started_us > a.manifest.fit_through_us
        || a.calibration_started_us <= a.manifest.fit_through_us
        || a.calibration_started_us > a.manifest.calibration_through_us
        || a.valid_from_us <= a.manifest.calibration_through_us
        || a.valid_until_us <= a.valid_from_us
    {
        return Err(InputReason::FutureInput.into());
    }
    let n = a.ordered_residuals_bps.len();
    if a.minimum_calibration_samples == 0
        || a.minimum_calibration_samples > MAX_CALIBRATION_RESIDUALS
    {
        return Err(InputReason::OutOfRange.into());
    }
    if n < a.minimum_calibration_samples {
        return Err(InputReason::Warming.into());
    }
    if a.ordered_residuals_bps.windows(2).any(|v| v[0] > v[1]) {
        return Err(InputReason::InvalidRange.into());
    }
    let offsets =
        [1usize, 5, 9].map(|numerator| a.ordered_residuals_bps[(n * numerator).div_ceil(10) - 1]);
    let mut manifest = a.manifest.clone();
    manifest.identity = id;
    manifest.admission = r.admission.cloned();
    let result = Arc::new(PreparedBaseline {
        settings: Arc::clone(r.settings),
        artifact: a,
        manifest,
        offsets,
        budget: r.available_bytes.min(ANALYSIS_TOTAL_BYTES),
        digest,
        sampled_procedure: false,
    });
    result.validate_at(r.settings, r.as_of_us)?;
    if result
        .requested_owned_bytes()
        .is_none_or(|n| n.saturating_add(PREPARE_RESERVE) > result.budget)
    {
        return Err(InputReason::Capacity.into());
    }
    Ok(result)
}
