//! F3 runtime delegation; numerical semantics belong to the pure domain owner.
use super::{ingress::FamilyIngressSnapshot, mapper::ObservationWorkItem};
use v2_market_observation::{
    FamilySnapshot, LimitationCode, ObservationAvailability, ObservationFamily,
    positioning::top_position::{
        snapshot::TopTraderPositionObservationSnapshot, state::TopTraderPositionState,
    },
};
use v2_runtime_core::SharedSettingsSnapshot;

pub(super) struct TopPositionOwner {
    state: TopTraderPositionState,
    pub(super) access: super::top_position_source::access::SharedAccess,
}
impl TopPositionOwner {
    pub(super) fn with_access(
        settings: &SharedSettingsSnapshot,
        access: super::top_position_source::access::SharedAccess,
    ) -> Self {
        Self {
            state: TopTraderPositionState::new(settings.clone()),
            access,
        }
    }
    #[cfg(test)]
    pub(super) fn new(settings: &SharedSettingsSnapshot) -> Self {
        Self {
            state: TopTraderPositionState::new(settings.clone()),
            access: Default::default(),
        }
    }
    pub(super) fn apply(
        &mut self,
        item: &ObservationWorkItem,
        now_us: u64,
        families: &mut [FamilySnapshot],
    ) -> Option<usize> {
        let index = usize::from(ObservationFamily::TopTraderPositionRatio.code() - 1);
        let previous = families[index].last_receive_time_us;
        let generation = families[index].generation;
        if !self.state.apply(
            v2_market_observation::positioning::top_position::from_typed_observation(
                item.observation,
            )?,
            &item.settings,
            now_us,
        ) {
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
                recorder.try_record_top_position_lazy(
                    item.observation,
                    item.settings.clone(),
                    || {
                        let change = self.state.change_snapshot(now_us)?;
                        Some((
                            change.as_metric(),
                            v2_market_dataset::TopTraderPositionRecordContext {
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
        let family =
            &mut families[usize::from(ObservationFamily::TopTraderPositionRatio.code() - 1)];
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
    pub(super) fn snapshot(&self, now_us: u64) -> Option<TopTraderPositionObservationSnapshot> {
        self.state.snapshot(now_us)
    }
    pub(super) fn snapshot_pair(&self, now_us: u64) -> Option<(TopTraderPositionObservationSnapshot, v2_market_observation::positioning::top_position::change_qualification::QualifiedTopTraderPositionChangeSnapshot)>{
        self.state.snapshot_pair(now_us)
    }
}

/// Publication-only ingress loss cannot silently leave F3 values authoritative.
/// Recorder loss remains separate and never becomes an online data prerequisite.
pub(super) fn apply_publication(
    snapshot: &mut Option<TopTraderPositionObservationSnapshot>,
    family: &mut FamilySnapshot,
    ingress: &FamilyIngressSnapshot,
) {
    if family.family != ObservationFamily::TopTraderPositionRatio {
        return;
    }
    let Some(snapshot) = snapshot else {
        return;
    };
    v2_market_observation::positioning::top_position::change_qualification::apply_publication_gate(
        snapshot,
        v2_market_observation::positioning::top_position::snapshot::TopTraderPositionPublicationGate {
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
