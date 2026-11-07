use std::sync::Arc;

use v2_market_dataset::RpiDepthRecorderPressure;
use v2_market_observation::{RpiDepthBookSnapshot, RpiDepthObservation, RpiDepthQualitySnapshot};
use v2_runtime_core::SharedSettingsSnapshot;

use super::{
    rpi_depth_ingress::RpiDepthIngressSnapshot, rpi_depth_status::RpiDepthRuntimeSnapshot,
};

#[derive(Default)]
pub(super) struct RpiDepthOperationalState {
    generation: Option<u64>,
    last_delta_receive_time_us: Option<u64>,
    observed_cadence_us: Option<u64>,
}

impl RpiDepthOperationalState {
    pub(super) fn observe(&mut self, observation: &RpiDepthObservation) {
        match observation {
            RpiDepthObservation::Snapshot(value) => {
                self.generation = Some(value.identity.source_generation);
                self.last_delta_receive_time_us = None;
                self.observed_cadence_us = None;
            }
            RpiDepthObservation::Delta(value) => {
                if self.generation != Some(value.identity.source_generation) {
                    self.generation = Some(value.identity.source_generation);
                    self.last_delta_receive_time_us = None;
                    self.observed_cadence_us = None;
                }
                self.observed_cadence_us = self
                    .last_delta_receive_time_us
                    .and_then(|previous| value.transport_receive_time_us.checked_sub(previous));
                self.last_delta_receive_time_us = Some(value.transport_receive_time_us);
            }
        }
    }

    #[cfg(test)]
    pub(super) const fn observed_cadence_us(&self) -> Option<u64> {
        self.observed_cadence_us
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn snapshot(
        &self,
        settings: &SharedSettingsSnapshot,
        transport_failure_reason: Option<Arc<str>>,
        book: Option<RpiDepthBookSnapshot>,
        quality: RpiDepthQualitySnapshot,
        ingress_pressure: RpiDepthIngressSnapshot,
        recorder_pressure: Option<RpiDepthRecorderPressure>,
    ) -> RpiDepthRuntimeSnapshot {
        RpiDepthRuntimeSnapshot {
            settings_revision: settings.revision(),
            settings_fingerprint: settings.fingerprint(),
            transport_failure_reason,
            observed_cadence_us: self.observed_cadence_us,
            best_bid_ticks: book
                .as_ref()
                .and_then(|value| value.bids.first())
                .map(|value| value.price.0),
            best_ask_ticks: book
                .as_ref()
                .and_then(|value| value.asks.first())
                .map(|value| value.price.0),
            ingress_pressure,
            recorder_enabled: settings
                .candidate()
                .observation_policy
                .companion_recording_enabled,
            recorder_pressure,
            book,
            quality,
        }
    }
}
