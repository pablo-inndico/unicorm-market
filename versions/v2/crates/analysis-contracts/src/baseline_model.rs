//! Estimator boundary and output validation. No fitting or forecast implementation.
use crate::{BaselineModel, FeatureSchema, InputReason, NativeFeatureVector};
use std::sync::Arc;
use v2_runtime_core::{
    BasisPoints, DurationMicros, MarketType, SharedSettingsSnapshot, UnixMicros, Venue,
};
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ModelIdentity {
    pub kind: BaselineModel,
    pub version: String,
    pub features: FeatureSchema,
    pub instrument: String,
    pub venue: Venue,
    pub market_type: MarketType,
    pub horizon_us: DurationMicros,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum StudyDisposition {
    Accepted,
    /// Registered adaptive procedure, not individual held-out evidence for this fit.
    ProcedureAccepted,
    Rejected,
    Inconclusive,
}
impl StudyDisposition {
    pub const fn allows_prediction(self) -> bool {
        matches!(self, Self::Accepted | Self::ProcedureAccepted)
    }
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AdmissionIdentity {
    pub report_id: String,
    pub model: ModelIdentity,
    pub evaluated_through_us: UnixMicros,
    pub disposition: StudyDisposition,
}
#[derive(Clone, Debug)]
pub struct ModelManifest {
    pub schema_version: u16,
    pub identity: ModelIdentity,
    pub fit_through_us: UnixMicros,
    pub calibration_through_us: UnixMicros,
    pub admission: Option<AdmissionIdentity>,
}
impl ModelManifest {
    pub fn validate(&self, s: &SharedSettingsSnapshot, now: UnixMicros) -> Result<(), InputReason> {
        if self.schema_version != 1 {
            return Err(InputReason::UnsupportedSchema);
        }
        self.identity.features.validate(s)?;
        if self.identity.version.is_empty()
            || self.identity.version.len() > 128
            || self.identity.kind != self.identity.features.model
        {
            return Err(InputReason::WrongModel);
        }
        if self.identity.instrument != s.pair().as_str()
            || self.identity.venue != s.candidate().venue
            || self.identity.market_type != s.candidate().market_type
        {
            return Err(InputReason::WrongSource);
        }
        if self.identity.horizon_us != s.candidate().operation_horizon_us {
            return Err(InputReason::WrongHorizon);
        }
        if self.fit_through_us > self.calibration_through_us || self.calibration_through_us >= now {
            return Err(InputReason::FutureInput);
        }
        if let Some(a) = &self.admission {
            if a.model != self.identity || a.report_id.is_empty() || a.report_id.len() > 256 {
                return Err(InputReason::WrongModel);
            }
            if (a.disposition != StudyDisposition::ProcedureAccepted
                && a.evaluated_through_us < self.calibration_through_us)
                || a.evaluated_through_us >= now
            {
                return Err(InputReason::FutureInput);
            }
            if a.disposition == StudyDisposition::ProcedureAccepted {
                let valid = [
                    crate::LIVE_STUDY_VERSION,
                    crate::SAMPLED_LIVE_STUDY_VERSION,
                    crate::CALENDAR_LIVE_STUDY_VERSION,
                ]
                .iter()
                .any(|v| {
                    a.report_id
                        .strip_prefix(&format!("procedure:{v}:"))
                        .is_some_and(|d| crate::ArtifactDigest::from_hex(d).is_some())
                });
                if !valid {
                    return Err(InputReason::WrongModel);
                }
            }
        }
        Ok(())
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AnalysisState {
    Disabled,
    Warming,
    Advisory,
    Available,
    Stale,
    Unavailable,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TerminalEstimate {
    pub center_bps: BasisPoints,
    pub q10_bps: BasisPoints,
    pub q50_bps: BasisPoints,
    pub q90_bps: BasisPoints,
}
#[derive(Clone, Debug)]
pub struct AnalysisSnapshot {
    pub schema_version: u16,
    pub measurement_schema_version: u32,
    pub settings: SharedSettingsSnapshot,
    pub model: Option<ModelIdentity>,
    pub state: AnalysisState,
    pub reason: InputReason,
    pub assessed_at_us: UnixMicros,
    pub expires_at_us: UnixMicros,
    pub estimate: Option<TerminalEstimate>,
    pub inputs: Option<Arc<NativeFeatureVector>>,
}
impl AnalysisSnapshot {
    pub fn validate(
        &self,
        manifest: Option<&ModelManifest>,
        expected_input: Option<&Arc<NativeFeatureVector>>,
        s: &SharedSettingsSnapshot,
        now: UnixMicros,
    ) -> Result<(), InputReason> {
        if self.schema_version != 1
            || self.measurement_schema_version
                != v2_runtime_core::INTERNAL_MEASUREMENT_SCHEMA_VERSION
        {
            return Err(InputReason::UnsupportedSchema);
        }
        if !Arc::ptr_eq(&self.settings, s) {
            return Err(InputReason::ForeignSettings);
        }
        if self.assessed_at_us > now {
            return Err(InputReason::FutureInput);
        }
        if let Some(expected) = expected_input {
            let actual = self.inputs.as_ref().ok_or(InputReason::MissingInput)?;
            if !Arc::ptr_eq(actual, expected) {
                return Err(InputReason::MissingProvenance);
            }
        }
        let active = self.estimate.is_some() || self.state == AnalysisState::Available;
        if active
            && !matches!(
                self.state,
                AnalysisState::Available | AnalysisState::Advisory
            )
        {
            return Err(InputReason::WrongModel);
        }
        if active {
            if self.reason != InputReason::None {
                return Err(InputReason::WrongModel);
            }
            let m = manifest.ok_or(InputReason::MissingArtifact)?;
            m.validate(s, self.assessed_at_us)?;
            if self.model.as_ref() != Some(&m.identity) {
                return Err(InputReason::WrongModel);
            }
            if self.expires_at_us <= self.assessed_at_us
                || now > self.expires_at_us
                || self.expires_at_us - self.assessed_at_us
                    > s.operation_profile().policy.profile_expiry_us
            {
                return Err(InputReason::Stale);
            }
            if !m
                .admission
                .as_ref()
                .is_some_and(|a| a.disposition.allows_prediction())
            {
                return Err(InputReason::NotAdmitted);
            }
            if self.inputs.is_none() {
                return Err(InputReason::MissingInput);
            }
            if expected_input.is_none() {
                return Err(InputReason::MissingProvenance);
            }
            super::baseline_result::validate_inputs(
                self.inputs.as_ref().ok_or(InputReason::MissingInput)?,
                s,
                &m.identity,
                self.assessed_at_us,
            )?;
            let e = self.estimate.ok_or(InputReason::MissingInput)?;
            if [e.center_bps, e.q10_bps, e.q50_bps, e.q90_bps]
                .into_iter()
                .any(|x| !x.is_finite())
            {
                return Err(InputReason::NonFinite);
            }
            if e.q10_bps > e.q50_bps || e.q50_bps > e.q90_bps {
                return Err(InputReason::InvalidRange);
            }
        } else if self.estimate.is_some() || self.reason == InputReason::None {
            return Err(InputReason::WrongModel);
        }
        Ok(())
    }
}
/// Implementations retain the SAME complete Settings Arc and consume native units.
/// No I/O/training is permitted here; the outer lane owns deadline/failure isolation.
pub trait EstimatorPort: Send + Sync {
    fn settings(&self) -> &SharedSettingsSnapshot;
    fn manifest(&self) -> &ModelManifest;
    fn estimate(
        &self,
        input: &Arc<NativeFeatureVector>,
        as_of_us: UnixMicros,
    ) -> Result<AnalysisSnapshot, InputReason>;
}
