use super::*;
use std::mem::size_of;
fn identity(id: &ModelIdentity) -> usize {
    size_of::<ModelIdentity>()
        + id.version.capacity()
        + id.instrument.capacity()
        + id.features.version.capacity()
        + id.features.fields.capacity() * size_of::<NativeMetricContract>()
}
fn manifest(m: &ModelManifest) -> usize {
    identity(&m.identity)
        + m.admission
            .as_ref()
            .map_or(0, |a| a.report_id.capacity() + identity(&a.model))
}
impl PreparedBaseline {
    /// Conservative requested ownership, including the SAME complete Settings allocation once.
    pub fn requested_owned_bytes(&self) -> Option<usize> {
        let a = &self.artifact;
        let bytes = size_of::<Self>()
            + size_of::<BaselineArtifact>()
            + 32
            + manifest(&a.manifest)
            + manifest(&self.manifest)
            + a.dataset_id.capacity()
            + a.fit_run_id.capacity()
            + a.calibration_run_id.capacity()
            + a.coefficients.capacity() * size_of::<ModelCoefficient>()
            + a.ordered_residuals_bps.capacity() * size_of::<v2_runtime_core::BasisPoints>();
        bytes
            .checked_add(self.settings.requested_allocation_bytes()?)?
            .checked_add(16)
    }
}
