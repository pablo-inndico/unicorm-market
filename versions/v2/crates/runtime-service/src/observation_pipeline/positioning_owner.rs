//! F1 runtime delegation; numerical semantics belong to the pure domain owner.
use super::{ingress::FamilyIngressSnapshot, mapper::ObservationWorkItem};
use v2_market_observation::{
    FamilySnapshot, LimitationCode, ObservationAvailability, ObservationFamily,
    positioning::{snapshot::GlobalAccountObservationSnapshot, state::GlobalAccountState},
};
use v2_runtime_core::SharedSettingsSnapshot;

pub(super) struct PositioningOwner {
    state: GlobalAccountState,
}
impl PositioningOwner {
    pub(super) fn new(settings: &SharedSettingsSnapshot) -> Self {
        Self {
            state: GlobalAccountState::new(settings.clone()),
        }
    }
    pub(super) fn apply(
        &mut self,
        item: &ObservationWorkItem,
        now_us: u64,
        families: &mut [FamilySnapshot],
    ) -> Option<usize> {
        let index = usize::from(ObservationFamily::GlobalAccountRatio.code() - 1);
        let previous = families[index].last_receive_time_us;
        let generation = families[index].generation;
        if !self.state.apply(item.observation, &item.settings, now_us) {
            return None;
        }
        self.refresh(now_us, families);
        let family = &mut families[index];
        if family.generation == generation && previous > 0 && family.last_receive_time_us > previous
        {
            family.telemetry.observed_cadence_us = Some(family.last_receive_time_us - previous);
        }
        Some(index)
    }
    /// Apply once, then optionally record against the original capture binding.
    /// Failed recording never changes the source assessment or live value.
    pub(super) fn apply_and_record(
        &mut self,
        item: &ObservationWorkItem,
        now_us: u64,
        families: &mut [FamilySnapshot],
    ) -> Option<usize> {
        let index = self.apply(item, now_us, families)?;
        if let Some(recorder) = item.capture_binding.recorder() {
            let outcome = if item.settings.schema_version() < 9 {
                // Unsupported legacy policy still owns its value-free upgrade receipt.
                recorder.try_record(item.observation, item.settings.clone())
            } else {
                recorder.try_record_global_account_lazy(
                    item.observation,
                    item.settings.clone(),
                    || {
                        let change = self.state.change_snapshot(now_us)?;
                        Some((
                            change.as_metric(),
                            v2_market_dataset::GlobalAccountRecordContext {
                                application_ordinal: change.application_ordinal?,
                                admitted_at_us: now_us,
                            },
                        ))
                    },
                )
            };
            debug_assert_ne!(
                outcome,
                v2_market_dataset::ObservationAdmission::StaleSettings
            );
        }
        Some(index)
    }
    pub(super) fn refresh(&self, now_us: u64, families: &mut [FamilySnapshot]) {
        let Some(snapshot) = self.snapshot(now_us) else {
            return;
        };
        let family = &mut families[usize::from(ObservationFamily::GlobalAccountRatio.code() - 1)];
        if snapshot.source_generation != family.generation {
            family.telemetry.recoveries = family
                .telemetry
                .recoveries
                .saturating_add(u64::from(family.generation > 0));
            family.telemetry.observed_cadence_us = None;
        }
        family.generation = snapshot.source_generation;
        family.last_source = snapshot.latest.map(|v| v.header.sample.source);
        family.last_sequence = 0; // Explicitly unreported native provider sequence.
        family.observed = snapshot.reported_receipts;
        family.last_receive_time_us = snapshot
            .latest
            .map_or(0, |v| v.header.sample.receive_time_us);
        family.availability = snapshot.availability;
        family.limitations = snapshot.limitations.iter().collect();
        family.telemetry.freshness_us = snapshot.provider_age_us.unwrap_or_default();
    }
    pub(super) fn snapshot(&self, now_us: u64) -> Option<GlobalAccountObservationSnapshot> {
        self.state.snapshot(now_us)
    }
    pub(super) fn snapshot_pair(&self, now_us: u64) -> Option<(GlobalAccountObservationSnapshot, v2_market_observation::positioning::change_qualification::QualifiedGlobalAccountChangeSnapshot)>{
        self.state.snapshot_pair(now_us)
    }
}

/// Publication-only ingress loss cannot silently leave F1 values authoritative.
/// Recorder loss remains separate and never becomes an online data prerequisite.
pub(super) fn apply_publication(
    snapshot: &mut Option<GlobalAccountObservationSnapshot>,
    family: &mut FamilySnapshot,
    ingress: &FamilyIngressSnapshot,
) {
    if family.family != ObservationFamily::GlobalAccountRatio {
        return;
    }
    let Some(snapshot) = snapshot else {
        return;
    };
    v2_market_observation::positioning::change_qualification::apply_publication_gate(
        snapshot,
        v2_market_observation::positioning::snapshot::GlobalAccountPublicationGate {
            ingress_generation: ingress.generation,
            ingress_authoritative: ingress.authoritative,
        },
    );
    let recorder_loss = family.limitations.contains(&LimitationCode::RecorderLoss);
    family.availability = snapshot.availability;
    let mut limitations = snapshot.limitations;
    if recorder_loss {
        limitations.insert(LimitationCode::RecorderLoss);
        if family.availability == ObservationAvailability::Authoritative {
            family.availability = ObservationAvailability::Partial;
        }
    }
    family.telemetry.freshness_us = snapshot.provider_age_us.unwrap_or_default();
    if !ingress.authoritative {
        family.availability = ObservationAvailability::Unavailable;
        limitations.insert(LimitationCode::AdmissionLoss);
    }
    if family.limitations.iter().copied().ne(limitations.iter()) {
        family.limitations = limitations.iter().collect();
    }
}

#[cfg(test)]
#[path = "positioning_owner_change_spec.rs"]
mod change_spec;
