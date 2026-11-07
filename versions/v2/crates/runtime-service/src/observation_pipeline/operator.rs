#[cfg(test)]
use std::sync::Arc;

#[cfg(test)]
use v2_market_observation::ObservationSnapshot;

use super::{
    ObservationAppendixRead, ObservationPipeline,
    rpi_depth_status::RpiDepthStateCacheRead,
    status::{self, ObservationPublicationRead},
};

impl ObservationPipeline {
    /// Best-effort observer diagnostic, independent from appendix readiness.
    /// The fixed cursor deduplicates status, not Settings or market payloads.
    /// Busy metadata retries later; poison/incoherence is reportable without
    /// a first cause. Formatting/logging happens outside the ledger guard.
    pub(crate) fn take_completion_diagnostic(
        &self,
        previous: &mut Option<[u64; 7]>,
    ) -> Option<String> {
        use super::completion::ledger::LedgerRead;
        let LedgerRead::Ready(snapshot) = self.ledger.try_snapshot() else {
            return None;
        };
        let coherent = snapshot.is_coherent();
        let key = [
            snapshot.completed_owners,
            snapshot.joined_owners,
            snapshot.not_spawned_owners,
            snapshot.detected_failed_owners,
            snapshot.failed_completed_owners,
            u64::from(snapshot.poisoned),
            u64::from(coherent),
        ];
        if previous.as_ref() == Some(&key) {
            return None;
        }
        *previous = Some(key);
        if snapshot.detected_failed_owners == 0 && !snapshot.poisoned && coherent {
            return None;
        }
        let cause = snapshot.first_failure.as_ref().map_or_else(
            || "first_cause=unavailable".to_owned(),
            |failure| {
                format!(
                    "first_revision={};first_fingerprint={:016x};first_cause={}",
                    failure.settings.revision(),
                    failure.settings.fingerprint(),
                    failure.reason.as_str()
                )
            },
        );
        Some(format!(
            "observation cleanup: completed={};joined={};not_spawned={};detected_failed={};failed_completed={};poisoned={};coherent={};{}",
            snapshot.completed_owners,
            snapshot.joined_owners,
            snapshot.not_spawned_owners,
            snapshot.detected_failed_owners,
            snapshot.failed_completed_owners,
            snapshot.poisoned,
            coherent,
            cause
        ))
    }

    #[cfg(test)]
    pub(crate) fn snapshot(&self) -> Option<Arc<ObservationSnapshot>> {
        self.cache.try_snapshot()
    }

    #[cfg(test)]
    pub(crate) fn operator_appendix(&self) -> Option<String> {
        match self.try_operator_appendix() {
            ObservationAppendixRead::Ready(appendix) => appendix,
            ObservationAppendixRead::Delayed => None,
        }
    }

    #[cfg(test)]
    pub(crate) fn try_operator_appendix(&self) -> ObservationAppendixRead {
        self.read_appendix(None)
    }

    /// Compose only with the complete core snapshot already being published.
    /// This identity query is not a reduced Settings/configuration object.
    pub(crate) fn try_operator_appendix_for_core(
        &self,
        core: &v2_runtime_core::OperatorSnapshot,
    ) -> ObservationAppendixRead {
        self.read_appendix(Some(core))
    }

    fn read_appendix(
        &self,
        core: Option<&v2_runtime_core::OperatorSnapshot>,
    ) -> ObservationAppendixRead {
        // Keep the installed plan stable through framing. Neither a Pending
        // payload nor a concurrent revision may mix an old appendix with core.
        let Ok(current) = self.active.try_read() else {
            return ObservationAppendixRead::Delayed;
        };
        let Some(plan) = current.as_ref() else {
            return ObservationAppendixRead::Ready(None);
        };
        let revision = plan.settings.revision();
        let fingerprint = plan.settings.fingerprint();
        if core.is_some_and(|core| {
            core.applied_revision != Some(revision) || core.applied_fingerprint != Some(fingerprint)
        }) {
            return ObservationAppendixRead::Delayed;
        }
        let policy = &plan.settings.candidate().observation_policy;
        if policy.is_disabled_default() {
            return ObservationAppendixRead::Ready(None);
        }
        let Some(active) = plan.active.as_ref().filter(|active| !active.unavailable()) else {
            return ObservationAppendixRead::Delayed;
        };
        if !policy.operator_appendix_enabled {
            return ObservationAppendixRead::Ready(None);
        }
        let publication = match self.cache.try_read_publication_for(active.epoch) {
            ObservationPublicationRead::Ready(Some(publication)) => publication,
            ObservationPublicationRead::Ready(None) | ObservationPublicationRead::Delayed => {
                return ObservationAppendixRead::Delayed;
            }
        };
        if !publication.matches_settings(&plan.settings) {
            return ObservationAppendixRead::Delayed;
        }
        let snapshot = publication.snapshot;
        let rpi_depth = if policy.rpi_depth_source {
            match self.rpi_supervisor.try_snapshot() {
                RpiDepthStateCacheRead::Ready(Some(snapshot))
                    if coherent_rpi_snapshot(&snapshot, revision, fingerprint) =>
                {
                    Some(snapshot)
                }
                RpiDepthStateCacheRead::Ready(None)
                | RpiDepthStateCacheRead::Ready(Some(_))
                | RpiDepthStateCacheRead::Delayed => return ObservationAppendixRead::Delayed,
            }
        } else {
            None
        };
        if active.unavailable() {
            return ObservationAppendixRead::Delayed;
        }
        ObservationAppendixRead::Ready(status::encode_operator_appendix_with_dataset(
            &snapshot,
            rpi_depth.as_deref(),
            publication.history_dataset.as_ref(),
            policy.max_operator_appendix_bytes,
        ))
    }
}

fn coherent_rpi_snapshot(
    snapshot: &super::rpi_depth_status::RpiDepthRuntimeSnapshot,
    revision: u64,
    fingerprint: u64,
) -> bool {
    snapshot.settings_revision == revision
        && snapshot.settings_fingerprint == fingerprint
        && snapshot.book.as_ref().is_none_or(|book| {
            book.identity.settings_revision == revision
                && book.identity.settings_fingerprint == fingerprint
        })
}
