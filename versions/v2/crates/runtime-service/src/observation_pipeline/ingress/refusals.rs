//! Negative delivery evidence never establishes source or capture authority.
use super::*;
use crate::observation_pipeline::{mapper, open_interest_audit::CaptureBinding};
use v2_market_dataset::ObservationLossSource;
use v2_market_observation::TypedObservation;

#[derive(Default)]
pub(super) struct RefusalTelemetry {
    pub(super) count: AtomicU64,
    pub(super) generation: AtomicU64,
    pub(super) boundaries: AtomicUsize,
    pub(super) overflow: AtomicU64,
}

impl ObservationIngress {
    #[cfg(test)]
    pub(in crate::observation_pipeline) fn refusal_lineage_for_test(
        &self,
    ) -> Vec<(ObservationIngressLoss, Option<ObservationLossSource>, bool)> {
        let mut result = Vec::new();
        for partition in self.partitions.iter() {
            if let Ok(losses) = partition.telemetry.losses.try_lock() {
                result.extend(
                    losses
                        .iter()
                        .map(|v| (v.loss, v.source_scope, v.binding.id().is_none())),
                );
            }
        }
        result
    }

    /// Retains validated origin metadata without rebinding it to this ingress.
    pub(in crate::observation_pipeline) fn record_observation_refusal(
        &self,
        observation: TypedObservation,
        origin: &SharedSettingsSnapshot,
    ) -> bool {
        let Some(scope) = ObservationLossSource::from_observation(observation) else {
            return false;
        };
        self.record_refusal(mapper::loss_from_observation(&observation), scope, origin)
    }

    pub(in crate::observation_pipeline) fn record_refusal(
        &self,
        loss: ObservationIngressLoss,
        scope: ObservationLossSource,
        origin: &SharedSettingsSnapshot,
    ) -> bool {
        let source = scope.source;
        if !buffered_family(loss.family, &self.settings)
            || source.settings_revision != origin.revision()
            || source.settings_fingerprint != origin.fingerprint()
            || source.pair.as_str() != origin.pair().as_str()
            || source.source_generation == 0
            || source.source_generation != loss.source_generation
            || loss.event_time_us > loss.receive_time_us
        {
            return false;
        }
        let Some(_lease) = self.gate.try_enter() else {
            return false;
        };
        let telemetry = &self.partitions[usize::from(loss.family.code() - 1)].telemetry;
        telemetry.refusals.count.fetch_add(1, Ordering::Relaxed);
        telemetry
            .refusals
            .generation
            .fetch_max(loss.source_generation, Ordering::Relaxed);
        telemetry.retain_scoped_lineage(loss, CaptureBinding::unbound(), Some(scope), true);
        true
    }
}

#[cfg(test)]
#[path = "refusals_spec.rs"]
mod spec;
