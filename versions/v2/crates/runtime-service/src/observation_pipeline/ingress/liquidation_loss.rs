//! Source-scoped volatile loss quality; never a recorder receipt or event journal.
use super::{ObservationIngressLoss, ObservationWorkItem};
use std::sync::{Arc, Mutex, atomic::AtomicU64};
use v2_market_observation::{
    MarketFamily, ObservationFamily, SourceIdentity, SourceRoute, VenueId,
};
use v2_runtime_core::SharedSettingsSnapshot;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) struct LiquidationLossSnapshot {
    pub(crate) generation: u64,
    pub(crate) receive_time_us: u64,
    pub(crate) opaque_generation: u64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum LiquidationLossReadError {
    Contended,
    Poisoned,
}

pub(crate) struct LiquidationLossTracker {
    settings: SharedSettingsSnapshot,
    latest: Mutex<(u64, u64)>,
    opaque_generation: AtomicU64,
}
impl LiquidationLossTracker {
    pub(super) fn new(settings: SharedSettingsSnapshot) -> Self {
        let latest = Mutex::new((0, 0));
        drop(latest.try_lock().expect("new source loss lock"));
        Self {
            settings,
            latest,
            opaque_generation: AtomicU64::new(0),
        }
    }
    #[cfg(test)]
    pub(crate) fn with_lock_for_test(&self, operation: impl FnOnce()) {
        let _held = self.latest.lock().unwrap();
        operation();
    }
    pub(crate) fn is_for(&self, settings: &SharedSettingsSnapshot) -> bool {
        Arc::ptr_eq(&self.settings, settings)
    }
    pub(super) fn observe(&self, loss: ObservationIngressLoss) {
        use std::sync::atomic::Ordering;
        if loss.family != ObservationFamily::ForcedLiquidation || loss.source_generation == 0 {
            return;
        }
        if loss.receive_time_us == 0 {
            self.opaque_generation
                .fetch_max(loss.source_generation, Ordering::AcqRel);
            return;
        }
        match self.latest.try_lock() {
            Ok(mut row) => {
                if loss.source_generation > row.0 {
                    *row = (loss.source_generation, loss.receive_time_us);
                } else if loss.source_generation == row.0 {
                    row.1 = row.1.max(loss.receive_time_us);
                }
            }
            Err(_) => {
                self.opaque_generation
                    .fetch_max(loss.source_generation, Ordering::AcqRel);
            }
        }
    }
    pub(super) fn observe_item(&self, item: &ObservationWorkItem) {
        if item.observation.header.family == ObservationFamily::ForcedLiquidation
            && valid_origin(
                &self.settings,
                &item.settings,
                item.observation.header.sample.source,
            )
        {
            self.observe(super::super::mapper::loss_from_observation(
                &item.observation,
            ));
        }
    }
    pub(crate) fn snapshot(&self) -> Result<LiquidationLossSnapshot, LiquidationLossReadError> {
        let row = self.latest.try_lock().map_err(|error| match error {
            std::sync::TryLockError::WouldBlock => LiquidationLossReadError::Contended,
            std::sync::TryLockError::Poisoned(_) => LiquidationLossReadError::Poisoned,
        })?;
        Ok(LiquidationLossSnapshot {
            generation: row.0,
            receive_time_us: row.1,
            opaque_generation: self
                .opaque_generation
                .load(std::sync::atomic::Ordering::Acquire),
        })
    }
}

pub(crate) fn valid_origin(
    own: &SharedSettingsSnapshot,
    supplied: &SharedSettingsSnapshot,
    source: SourceIdentity,
) -> bool {
    Arc::ptr_eq(own, supplied)
        && source.venue == VenueId::Binance
        && source.market_family == MarketFamily::UsdM
        && source.route == SourceRoute::ForcedLiquidation
        && source.pair.as_str() == own.pair().as_str()
        && source.source_generation > 0
        && source.settings_revision == own.revision()
        && source.settings_fingerprint == own.fingerprint()
}

#[cfg(test)]
#[path = "liquidation_loss_spec.rs"]
pub(crate) mod spec;
