//! Canonical positioning policy and append-only Settings schema support.
use super::*;

pub(super) const DEFAULT_POLL_US: DurationMicros = 300_000_000;
pub(super) const DEFAULT_STALE_US: DurationMicros = 600_000_000;
pub(super) const SCHEMA_VERSION: u32 = 9;
const PERIOD_US: DurationMicros = 300_000_000;
const MAX_POLL_US: DurationMicros = 86_400_000_000;

impl ObservationPolicy {
    /// Canonical provider period used by positioning cadence/age constraints.
    pub const POSITIONING_PERIOD_US: DurationMicros = PERIOD_US;

    pub(super) fn positioning_is_valid(&self) -> bool {
        self.positioning_pairs().into_iter().all(|(poll, stale)| {
            (PERIOD_US..=MAX_POLL_US).contains(&poll)
                && poll
                    .checked_add(PERIOD_US)
                    .is_some_and(|minimum| stale >= minimum)
        })
    }

    pub(super) fn positioning_requires_v9(&self) -> bool {
        self.global_account_ratio_sampler
            || self.top_trader_account_ratio_sampler
            || self.top_trader_position_ratio_sampler
            || self.positioning_pairs() != [(DEFAULT_POLL_US, DEFAULT_STALE_US); 3]
    }

    fn positioning_pairs(&self) -> [(DurationMicros, DurationMicros); 3] {
        [
            (
                self.global_account_ratio_poll_us,
                self.global_account_ratio_stale_after_us,
            ),
            (
                self.top_trader_account_ratio_poll_us,
                self.top_trader_account_ratio_stale_after_us,
            ),
            (
                self.top_trader_position_ratio_poll_us,
                self.top_trader_position_ratio_stale_after_us,
            ),
        ]
    }
}

pub(super) fn fields(candidate: &SettingsCandidate) -> [String; 6] {
    let p = &candidate.observation_policy;
    [
        p.global_account_ratio_poll_us,
        p.global_account_ratio_stale_after_us,
        p.top_trader_account_ratio_poll_us,
        p.top_trader_account_ratio_stale_after_us,
        p.top_trader_position_ratio_poll_us,
        p.top_trader_position_ratio_stale_after_us,
    ]
    .map(|value| value.to_string())
}

pub(super) fn decode(fields: &[&str], schema: u32) -> Result<[DurationMicros; 6], SettingsError> {
    let mut values = [
        DEFAULT_POLL_US,
        DEFAULT_STALE_US,
        DEFAULT_POLL_US,
        DEFAULT_STALE_US,
        DEFAULT_POLL_US,
        DEFAULT_STALE_US,
    ];
    if matches!(
        schema,
        SCHEMA_VERSION | book_analysis::SCHEMA_VERSION | adaptive_model::SCHEMA_VERSION
    ) {
        for (value, field) in values.iter_mut().zip(&fields[67..73]) {
            *value = field.parse().map_err(|_| SettingsError::CorruptRecord)?;
        }
    }
    Ok(values)
}

impl SettingsSnapshot {
    pub(super) fn hash_for_schema(
        candidate: &SettingsCandidate,
        schema: u32,
    ) -> Result<u64, SettingsError> {
        match schema {
            SETTINGS_SCHEMA_VERSION => Ok(fingerprint::legacy_v6(candidate)),
            SETTINGS_SCHEMA_VERSION_V7 => Ok(fingerprint::canonical_v7(candidate)),
            SETTINGS_SCHEMA_VERSION_V8 => Ok(fingerprint::canonical_v8(candidate)),
            SCHEMA_VERSION => Ok(fingerprint::canonical_v9(candidate)),
            book_analysis::SCHEMA_VERSION => Ok(book_analysis::hash(candidate)),
            adaptive_model::SCHEMA_VERSION => Ok(adaptive_model::hash(candidate)),
            _ => Err(SettingsError::UnsupportedSchema),
        }
    }
}

#[cfg(test)]
#[path = "positioning_spec.rs"]
mod spec;

/// Nonblocking operator session projection beside positioning policy support.
impl SettingsPort {
    /// Copies the session state without waiting; None means contention or poison.
    /// Callers must show unavailable/delayed, never infer an editable session.
    pub fn try_session_state(&self) -> Option<SessionState> {
        self.state.try_lock().ok().map(|state| state.state)
    }
}
#[cfg(test)]
mod operator_session_spec {
    use super::*;
    #[test]
    fn session_read_is_nonblocking_when_contended_and_reports_closed_open() {
        let port = SettingsPort::new();
        assert_eq!(port.try_session_state(), Some(SessionState::Closed));
        let guard = port.state.lock().unwrap();
        assert_eq!(port.try_session_state(), None);
        drop(guard);
        port.apply(SettingsCandidate::minimal("BTCUSDT")).unwrap();
        port.open_session().unwrap();
        assert_eq!(port.try_session_state(), Some(SessionState::Open));
    }
    #[test]
    fn poison_is_unavailable_not_an_editable_session() {
        let port = SettingsPort::new();
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _guard = port.state.lock().unwrap();
            panic!("poison fixture");
        }));
        assert_eq!(port.try_session_state(), None);
    }
}
