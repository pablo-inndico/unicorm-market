//! Applied-session binding for the existing pure liquidation component.
use crate::observation_pipeline::{
    ingress::{LiquidationLossTracker, valid_liquidation_origin},
    mapper::ObservationWorkItem,
};
use std::sync::Arc;
use v2_market_observation::{
    ObservationFamily, ObservationPayload,
    liquidation::{
        LiquidationApplyOutcome, LiquidationObservationSnapshot, LiquidationReducer,
        LiquidationSnapshotFact, LiquidationWindowView, MAX_LIQUIDATION_SAMPLES,
    },
};
use v2_runtime_core::SharedSettingsSnapshot;
mod emission;
mod quality;

pub(super) struct LiquidationOwner {
    settings: SharedSettingsSnapshot,
    losses: Option<Arc<LiquidationLossTracker>>,
    reducer: Option<LiquidationReducer>,
    latest: Option<LiquidationWindowView>,
    last_enriched: Option<LiquidationSnapshotFact>,
    generation: u64,
    missing_at_us: u64,
    invalid_at_us: u64,
    emission: emission::EmissionState,
    retired_raw: bool,
}
impl LiquidationOwner {
    pub(super) fn new(
        settings: &SharedSettingsSnapshot,
        losses: Option<Arc<LiquidationLossTracker>>,
    ) -> Self {
        let enabled = settings
            .candidate()
            .observation_policy
            .forced_liquidation_bridge
            && losses
                .as_ref()
                .is_some_and(|losses| losses.is_for(settings));
        let reducer = enabled
            .then(|| {
                LiquidationReducer::new(
                    settings.operation_profile().policy.fast_window_us,
                    settings
                        .candidate()
                        .observation_policy
                        .liquidation_queue_capacity
                        .saturating_mul(256)
                        .min(MAX_LIQUIDATION_SAMPLES),
                )
            })
            .flatten();
        let latest = reducer.as_ref().map(LiquidationReducer::view);
        Self {
            settings: settings.clone(),
            losses,
            reducer,
            latest,
            last_enriched: None,
            generation: 0,
            missing_at_us: 0,
            invalid_at_us: 0,
            emission: emission::EmissionState::default(),
            retired_raw: false,
        }
    }
    /// Return false only when this source must not mutate the ordinary raw family.
    pub(super) fn apply(&mut self, item: &ObservationWorkItem, now_us: u64) -> bool {
        if item.observation.header.family != ObservationFamily::ForcedLiquidation {
            return true;
        }
        let header = item.observation.header;
        if !valid_liquidation_origin(&self.settings, &item.settings, header.sample.source) {
            return false;
        }
        self.retired_raw = false;
        // Derived retirement cannot discard raw work already accepted by ingress.
        if header.sample.source.source_generation < self.generation {
            self.retired_raw = true;
            return true;
        }
        let rich = match item.observation.payload {
            ObservationPayload::ForcedLiquidationDetails(value) => Some(value),
            ObservationPayload::ForcedLiquidation { .. } => None,
            _ => return false,
        };
        if rich.is_some_and(|value| !value.matches_header(&header)) {
            return false;
        }
        if header.sample.receive_time_us > now_us {
            self.invalid_at_us = now_us;
            self.refresh(now_us);
            return false;
        }
        let Some(reducer) = self.reducer.as_mut() else {
            return true;
        };
        let pre_input_assessed_at_us = self.latest.map_or(0, |v| v.assessed_at_us);
        let generation = header.sample.source.source_generation;
        if generation > self.generation {
            reducer.reset();
            self.generation = generation;
            self.missing_at_us = 0;
            self.invalid_at_us = 0;
        }
        if let Some(value) = rich {
            let outcome = reducer.apply(value, header);
            if matches!(
                outcome,
                LiquidationApplyOutcome::Applied
                    | LiquidationApplyOutcome::AppliedCapacityLoss
                    | LiquidationApplyOutcome::RejectedArithmetic
            ) {
                self.last_enriched = Some(LiquidationSnapshotFact {
                    details: value,
                    sample: header.sample,
                    limitations: header.limitations,
                });
            }
            if matches!(
                outcome,
                LiquidationApplyOutcome::RejectedInvalid
                    | LiquidationApplyOutcome::RejectedIdentity
                    | LiquidationApplyOutcome::RejectedOrder
            ) {
                self.invalid_at_us = now_us;
            }
        } else {
            self.missing_at_us = self.missing_at_us.max(header.sample.receive_time_us);
        }
        quality::refresh(self, now_us, pre_input_assessed_at_us);
        true
    }
    pub(super) fn refresh(&mut self, now_us: u64) {
        let pre = self.latest.map_or(0, |v| v.assessed_at_us);
        quality::refresh(self, now_us, pre);
    }
    #[allow(
        dead_code,
        reason = "Internal state boundary is consumed by following tasks7.6/7.7."
    )]
    pub(super) fn view(&self) -> Option<LiquidationWindowView> {
        self.latest
    }
    /// Copy assessed state and same-generation input without refreshing quality.
    pub(super) fn snapshot(&self) -> Option<LiquidationObservationSnapshot> {
        Some(LiquidationObservationSnapshot {
            schema_version: 1,
            settings_revision: self.settings.revision(),
            settings_fingerprint: self.settings.fingerprint(),
            owner_generation: self.generation,
            latest: self
                .last_enriched
                .filter(|last| last.sample.source.source_generation == self.generation),
            window: self.latest?,
        })
    }
}
#[cfg(test)]
mod snapshot_spec;
#[cfg(test)]
mod spec;
