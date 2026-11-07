#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Stage {
    Ingress,
    Canonical,
    Market,
    Features,
    Thesis,
    Opportunity,
    Execution,
    Risk,
    Decision,
    Shadow,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Authority {
    Available,
    Advisory,
    Unavailable,
    Vetoed,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DecisionClass {
    Enter,
    Watch,
    Reject,
    NoTrade,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FailureCode {
    None,
    Stale,
    QueueSaturated,
    MissingAuthority,
    DeadlineMissed,
    PersistenceDegraded,
    InvalidConfiguration,
    UnsupportedSchema,
    CorruptRecord,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct StageHealth {
    pub authority: Authority,
    pub failure: FailureCode,
    pub latency_us: u64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct AssessmentEnvelope {
    pub stage: Stage,
    pub revision: u64,
    pub health: StageHealth,
}
