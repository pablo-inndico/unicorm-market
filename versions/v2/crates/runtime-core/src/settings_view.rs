use crate::{SessionState, SettingsCandidate, SettingsError, SettingsPort, SettingsSnapshot};

/// Presentation-only state for a future V2 console. It contains no trading logic.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SettingsViewState {
    Staged,
    Saved,
    OpenLocked,
    ValidationError,
    Unavailable,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SettingsViewModel {
    pub state: SettingsViewState,
    pub saved_revision: Option<u64>,
    pub saved_fingerprint: Option<u64>,
    pub pair: Option<String>,
    pub error: Option<SettingsError>,
}

impl SettingsViewModel {
    #[must_use]
    pub fn from_port(port: &SettingsPort) -> Self {
        match port.runtime_snapshot() {
            Some(snapshot) if port.state() == SessionState::Open => {
                Self::saved(snapshot.as_ref(), SettingsViewState::OpenLocked)
            }
            Some(snapshot) => Self::saved(snapshot.as_ref(), SettingsViewState::Saved),
            None => Self {
                state: SettingsViewState::Unavailable,
                saved_revision: None,
                saved_fingerprint: None,
                pair: None,
                error: None,
            },
        }
    }

    #[must_use]
    pub fn staged(candidate: &SettingsCandidate) -> Self {
        Self {
            state: SettingsViewState::Staged,
            saved_revision: None,
            saved_fingerprint: None,
            pair: Some(candidate.pair().as_str().to_owned()),
            error: candidate.validate().err(),
        }
    }

    #[must_use]
    pub fn saved(snapshot: &SettingsSnapshot, state: SettingsViewState) -> Self {
        Self {
            state,
            saved_revision: Some(snapshot.revision()),
            saved_fingerprint: Some(snapshot.fingerprint()),
            pair: Some(snapshot.pair().as_str().to_owned()),
            error: None,
        }
    }
}
