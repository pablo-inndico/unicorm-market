#[cfg(test)]
use v2_market_dataset::ObservationRecorderSet;
use v2_market_dataset::{ObservationLossLineage, ObservationLossRetention};
#[cfg(test)]
use v2_market_observation::ObservationFamily;

use crate::observation_pipeline::ingress::BoundIngressLoss;
#[cfg(test)]
use crate::observation_pipeline::ingress::ObservationIngress;

/// Returns bound-lane quiescence only, not full capture success. Call after
/// closed-plus-zero publishers for the final sweep. Unbound archival and
/// durable finalization results are separate requirements.
#[cfg(test)]
pub(crate) fn persist_ingress_losses(
    ingress: &ObservationIngress,
    current: Option<&ObservationRecorderSet>,
) -> bool {
    let drained = ingress.take_bound_losses();
    if let Some(recorder) = current {
        for family in ObservationFamily::ALL {
            if drained.poisoned_families & (1 << (family.code() - 1)) != 0 {
                // Quality only: never route an old capture's loss into this one.
                recorder.mark_accounting_failed(family);
            }
        }
    }
    for item in drained.items {
        item.persist(drained.poisoned_families);
    }
    !drained.contended
}

impl BoundIngressLoss {
    /// Borrowed transfer: the actor retains this binding until the call returns
    /// or explicitly invalidates an interrupted/uncertain transfer.
    pub(crate) fn persist(&self, poisoned_families: u16) {
        let loss = self.loss;
        let recorder = self.binding.recorder().expect("bound loss owns recorder");
        if poisoned_families & (1 << (loss.family.code() - 1)) != 0 {
            recorder.mark_accounting_failed(loss.family);
        }
        let mut lineage = ObservationLossLineage::legacy(
            loss.source_generation,
            loss.provider_sequence,
            loss.event_time_us,
            loss.receive_time_us,
        );
        if let Some(scope) = self.source_scope {
            lineage = lineage.with_source_scope(scope);
        }
        let accounted = recorder.try_record_loss_accounted(loss.family, lineage);
        if accounted.retention == ObservationLossRetention::Unaccounted {
            self.binding.note_family_lineage_overflow(loss.family);
        }
    }
}
