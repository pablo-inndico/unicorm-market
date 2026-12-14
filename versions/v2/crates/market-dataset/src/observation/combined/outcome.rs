use crate::observation::ObservationReplayError;

/// Why raw recorded data cannot establish the requested semantic capability.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ReplayLimitation {
    MissingReducerContext,
    MissingPublicationContext,
    UnresolvedLossScope,
    MissingColdPrefix,
    RecordedAssessmentOnly,
}

/// Arithmetic reconstruction and observed publication are different proof levels.
/// Neither variant recreates a live producer capability or trading authority.
#[derive(Clone, Debug, PartialEq)]
pub enum SemanticOutcome<T> {
    Absent,
    Reconstructed(T),
    ConditionalPublication(T),
    RecordedOnly(ReplayLimitation),
    Diverged(ObservationReplayError),
}

impl<T> SemanticOutcome<T> {
    pub(super) fn checked(result: Result<Option<T>, ObservationReplayError>) -> Self {
        match result {
            Ok(Some(value)) => Self::Reconstructed(value),
            Ok(None) => Self::Absent,
            Err(error) => Self::Diverged(error),
        }
    }
}

pub(super) fn error(path: impl Into<String>, reason: impl Into<String>) -> ObservationReplayError {
    ObservationReplayError {
        first_divergent_input: path.into(),
        reason: reason.into(),
    }
}
