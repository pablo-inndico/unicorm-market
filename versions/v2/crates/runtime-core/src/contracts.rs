use crate::{FailureCode, MarketEvent, SettingsSnapshot};

pub trait MarketInputPort {
    fn poll(&mut self) -> Result<Option<MarketEvent>, FailureCode>;
}
pub trait PublicationPort {
    fn publish(&mut self, envelope: AssessmentEnvelopeV2) -> Result<(), FailureCode>;
}
pub trait PersistencePort {
    fn persist(&mut self, envelope: AssessmentEnvelopeV2) -> Result<(), FailureCode>;
}
pub trait ReplayPort {
    fn replay(&self, revisions: &[u64]) -> Result<Vec<u64>, FailureCode>;
}
pub trait RiskPort {
    fn assess(&self, envelope: &AssessmentEnvelopeV2) -> Result<bool, FailureCode>;
}
pub trait ExecutionPort {
    fn evaluate(&self, envelope: &AssessmentEnvelopeV2) -> Result<bool, FailureCode>;
}
pub trait ShadowPort {
    fn apply(&mut self, envelope: &AssessmentEnvelopeV2) -> Result<(), FailureCode>;
}
pub trait OperatorSnapshotPort {
    fn snapshot(&self) -> Option<AssessmentEnvelopeV2>;
}
pub trait SettingsRepository {
    fn load_latest(&self) -> Result<Option<SettingsSnapshot>, FailureCode>;
    fn save(&self, snapshot: &SettingsSnapshot) -> Result<(), FailureCode>;
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct AssessmentEnvelopeV2 {
    pub revision: u64,
    pub authority: crate::Authority,
    pub readiness: Readiness,
    pub freshness_us: Option<u64>,
    pub deadline_us: u64,
    pub latency_us: u64,
    pub failure: FailureCode,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Readiness {
    Ready,
    Warming,
    Unavailable,
    Vetoed,
}
