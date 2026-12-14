//! Private report-derived authority; an external artifact cannot supply it.
use super::*;
#[derive(Debug)]
pub struct ProcedureQualification {
    protocol: Arc<FrozenStudyProtocol>,
    digest: ArtifactDigest,
    evaluated_through: UnixMicros,
}
impl ProcedureQualification {
    pub(super) fn from_report(
        protocol: Arc<FrozenStudyProtocol>,
        report: &LiveProcedureReport,
    ) -> Self {
        Self {
            protocol,
            digest: report.digest,
            evaluated_through: report.assessed_at_us,
        }
    }
    pub fn settings(&self) -> &SharedSettingsSnapshot {
        self.protocol.settings()
    }
    pub fn digest(&self) -> ArtifactDigest {
        self.digest
    }
    pub fn evaluated_through_us(&self) -> UnixMicros {
        self.evaluated_through
    }
    pub(crate) fn protocol_version(&self) -> &'static str {
        self.protocol.policy_version()
    }
    pub fn validate(&self, s: &SharedSettingsSnapshot, at: UnixMicros) -> Result<(), InputReason> {
        if !Arc::ptr_eq(self.settings(), s) {
            return Err(InputReason::ForeignSettings);
        }
        if at <= self.evaluated_through {
            return Err(InputReason::FutureInput);
        }
        if !matches!(
            self.protocol.policy_version(),
            LIVE_STUDY_VERSION | SAMPLED_LIVE_STUDY_VERSION | CALENDAR_LIVE_STUDY_VERSION
        ) {
            return Err(InputReason::WrongModel);
        }
        Ok(())
    }
}
/// Preserve model content; only trusted report-bound procedure admission is attached.
pub(crate) fn qualify_procedure_model(
    model: &Arc<BaselineEstimator>,
    proof: &ProcedureQualification,
    at: UnixMicros,
    available_bytes: usize,
) -> Result<Arc<BaselineEstimator>, InputReason> {
    proof.validate(model.settings(), at)?;
    let prepared = crate::baseline_artifact::prepare_procedure_instance(
        model.artifact().artifact().clone(),
        proof,
        at,
        available_bytes,
    )
    .map_err(|_| InputReason::NotAdmitted)?;
    Ok(Arc::new(BaselineEstimator::new(prepared)))
}
