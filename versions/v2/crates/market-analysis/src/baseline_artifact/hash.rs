//! Versioned length-prefixed canonical semantic hashing, never performed per inference.
use super::*;
use sha2::{Digest, Sha256};
struct Hash(Sha256);
impl Hash {
    fn new(tag: &str) -> Self {
        let mut h = Self(Sha256::new());
        h.text(tag);
        h
    }
    fn number(&mut self, v: u64) {
        self.0.update(v.to_le_bytes());
    }
    fn text(&mut self, s: &str) {
        self.number(s.len() as u64);
        self.0.update(s.as_bytes());
    }
    fn scalar(&mut self, v: f64) {
        self.number(v.to_bits());
    }
    fn finish(self) -> ArtifactDigest {
        ArtifactDigest(self.0.finalize().into())
    }
}
fn header(h: &mut Hash, a: &BaselineArtifact) {
    let m = &a.manifest;
    let id = &m.identity;
    let f = &id.features;
    h.number(u64::from(a.schema_version));
    h.number(u64::from(a.measurement_schema_version));
    h.text(a.target_unit.code());
    h.number(u64::from(m.schema_version));
    h.text(&format!("{:?}", id.kind));
    h.text(&id.version);
    h.text(&id.instrument);
    h.text(&format!("{:?}", id.venue));
    h.text(&format!("{:?}", id.market_type));
    h.number(id.horizon_us);
    h.number(u64::from(f.schema_version));
    h.number(u64::from(f.measurement_schema_version));
    h.text(&format!("{:?}", f.model));
    h.text(&f.version);
    h.number(f.fields.len() as u64);
    for field in &f.fields {
        h.text(&format!("{:?}", field.id));
        h.text(&format!("{:?}", field.namespace));
        h.text(field.definition_version);
        h.text(field.unit.code());
        h.text(&format!("{:?}", field.meaning));
    }
    h.number(a.fit_started_us);
    h.number(m.fit_through_us);
    h.text(&a.dataset_id);
    h.text(&a.fit_run_id);
    h.scalar(a.intercept_bps);
    h.number(a.coefficients.len() as u64);
    for &v in &a.coefficients {
        h.scalar(v);
    }
}
/// Identity of the exact fixed fit that produced the calibration residuals.
pub fn baseline_fit_digest(a: &BaselineArtifact) -> Result<ArtifactDigest, ArtifactError> {
    bounds(a)?;
    let mut h = Hash::new("baseline-fit-sha256-v1");
    header(&mut h, a);
    Ok(h.finish())
}
/// Content/version pin includes fit, calibration, required sample count and validity.
pub fn baseline_artifact_identity(
    a: &BaselineArtifact,
) -> Result<(ArtifactDigest, ModelIdentity), ArtifactError> {
    bounds(a)?;
    let mut h = Hash::new("baseline-artifact-sha256-v1");
    header(&mut h, a);
    h.number(a.calibration_started_us);
    h.number(a.manifest.calibration_through_us);
    h.text(&a.calibration_run_id);
    h.number(a.minimum_calibration_samples as u64);
    h.0.update(a.calibrated_fit.0);
    h.number(a.valid_from_us);
    h.number(a.valid_until_us);
    h.number(a.ordered_residuals_bps.len() as u64);
    for &v in &a.ordered_residuals_bps {
        h.scalar(v);
    }
    let digest = h.finish();
    let mut id = a.manifest.identity.clone();
    id.version = format!("{}@{}", id.version, digest.hex());
    Ok((digest, id))
}
