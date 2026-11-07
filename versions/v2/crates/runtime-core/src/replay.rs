use crate::DecisionClass;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ReplayInput {
    pub settings_revision: u64,
    pub event_revisions: Vec<u64>,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ReplayOutput {
    pub settings_revision: u64,
    pub canonical_revisions: Vec<u64>,
    pub decision: DecisionClass,
}

#[must_use]
pub fn replay(input: &ReplayInput) -> ReplayOutput {
    ReplayOutput {
        settings_revision: input.settings_revision,
        canonical_revisions: input.event_revisions.clone(),
        decision: DecisionClass::Watch,
    }
}
