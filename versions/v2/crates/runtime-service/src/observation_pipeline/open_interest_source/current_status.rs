//! One coherent quality observation with its captured source and complete Settings.
use crate::market_worker_open_interest::slot::CurrentOiSourceBinding;
use std::sync::Arc;
use v2_runtime_core::SharedSettingsSnapshot;

#[derive(Clone, Debug)]
pub(in crate::observation_pipeline) struct CurrentOiStatus {
    pub ordinal: Option<u64>,
    pub status: v2_market_data_binance::OpenInterestStatus,
    pub source: Option<CurrentOiSourceBinding>,
    pub settings: Option<SharedSettingsSnapshot>,
}
impl From<v2_market_data_binance::OpenInterestStatus> for CurrentOiStatus {
    fn from(status: v2_market_data_binance::OpenInterestStatus) -> Self {
        Self {
            ordinal: None,
            status,
            source: None,
            settings: None,
        }
    }
}
impl CurrentOiStatus {
    pub fn captured(
        status: v2_market_data_binance::OpenInterestStatus,
        source: CurrentOiSourceBinding,
        settings: SharedSettingsSnapshot,
        ordinal: u64,
    ) -> Option<Self> {
        (ordinal > 0
            && source.matches_settings(&settings)
            && super::map_current_quality(
                &status,
                &settings,
                source.generation(),
                ordinal,
                crate::now_us(),
            )
            .is_some())
        .then_some(Self {
            ordinal: Some(ordinal),
            status,
            source: Some(source),
            settings: Some(settings),
        })
    }
    pub fn valid_for(&self, settings: &SharedSettingsSnapshot) -> bool {
        match (&self.source, &self.settings) {
            (Some(source), Some(captured)) => {
                Arc::ptr_eq(captured, settings) && source.matches_settings(settings)
            }
            (None, None) => true, // Explicitly unbound compatibility quality; never data authority.
            _ => false,
        }
    }
    pub fn may_replace(&self, previous: &Self) -> bool {
        match (&self.source, &previous.source) {
            (None, Some(_)) => false,
            (Some(next), Some(old)) => {
                next.generation() > old.generation()
                    || (next.generation() == old.generation() && self.ordinal > previous.ordinal)
            }
            _ => true,
        }
    }
    pub fn same(&self, other: &Self) -> bool {
        self.status == other.status
            && self.source.as_ref().map(|s| s.generation())
                == other.source.as_ref().map(|s| s.generation())
            && match (&self.settings, &other.settings) {
                (Some(a), Some(b)) => Arc::ptr_eq(a, b),
                (None, None) => true,
                _ => false,
            }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn legacy_status_is_explicitly_unbound() {
        let status = CurrentOiStatus::from(v2_market_data_binance::OpenInterestStatus::default());
        assert!(status.source.is_none() && status.settings.is_none());
        assert!(status.same(&status));
    }
}
