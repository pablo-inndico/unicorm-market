use std::sync::{TryLockError, atomic::Ordering};

use super::super::open_interest_audit::CaptureBinding;
use super::{FamilyTelemetry, ObservationIngress, ObservationIngressLoss, ObservationWorkItem};
use v2_market_observation::ObservationFamily;

#[cfg(test)]
#[path = "scoped_loss_spec.rs"]
mod scoped_loss_spec;

pub(crate) struct BoundIngressLoss {
    pub(crate) loss: ObservationIngressLoss,
    pub(crate) binding: CaptureBinding,
    pub(crate) source_scope: Option<v2_market_dataset::ObservationLossSource>,
}

pub(crate) struct BoundLossDrain {
    pub(crate) items: Vec<BoundIngressLoss>,
    pub(crate) contended: bool,
    pub(crate) poisoned_families: u16,
}

impl FamilyTelemetry {
    pub(super) fn lost(&self, family: ObservationFamily, item: &ObservationWorkItem) {
        if let Some(observer) = self.liquidation_loss.as_ref() {
            observer.observe_item(item);
        }
        let sample = item.observation.header.sample;
        self.lost_scoped_lineage(
            ObservationIngressLoss {
                family,
                source_generation: sample.source.source_generation,
                provider_sequence: sample.provider_sequence,
                event_time_us: sample.event_time_us,
                receive_time_us: sample.receive_time_us,
            },
            item.capture_binding.clone(),
            v2_market_dataset::ObservationLossSource::from_observation(item.observation),
        );
    }

    pub(super) fn lost_lineage(&self, loss: ObservationIngressLoss, binding: CaptureBinding) {
        self.lost_scoped_lineage(loss, binding, None);
    }

    pub(super) fn lost_scoped_lineage(
        &self,
        loss: ObservationIngressLoss,
        binding: CaptureBinding,
        source_scope: Option<v2_market_dataset::ObservationLossSource>,
    ) {
        self.drops.fetch_add(1, Ordering::Relaxed);
        self.retain_scoped_lineage(loss, binding, source_scope, false);
    }

    pub(super) fn retain_scoped_lineage(
        &self,
        loss: ObservationIngressLoss,
        binding: CaptureBinding,
        source_scope: Option<v2_market_dataset::ObservationLossSource>,
        refusal: bool,
    ) {
        let mut losses = match self.losses.try_lock() {
            Ok(losses) => losses,
            Err(TryLockError::Poisoned(error)) => {
                self.poisoned.store(true, Ordering::Release);
                binding.note_accounting_failed(loss.family);
                error.into_inner()
            }
            Err(TryLockError::WouldBlock) => {
                self.overflow(loss.family, &binding, refusal);
                return;
            }
        };
        if losses.len() == self.loss_capacity {
            self.overflow(loss.family, &binding, refusal);
        } else {
            losses.push_back(BoundIngressLoss {
                loss,
                binding,
                source_scope,
            });
            let boundaries = if refusal {
                &self.refusals.boundaries
            } else {
                &self.loss_boundaries
            };
            boundaries.fetch_add(1, Ordering::Relaxed);
        }
    }

    fn overflow(&self, family: ObservationFamily, binding: &CaptureBinding, refusal: bool) {
        // Read at fallback, not only before try_lock: a concurrent drain may
        // have discovered poison while this publication was approaching it.
        if self.poisoned.load(Ordering::Acquire) {
            binding.note_accounting_failed(family);
        }
        let overflow = if refusal {
            &self.refusals.overflow
        } else {
            &self.lineage_overflow
        };
        overflow.fetch_add(1, Ordering::Relaxed);
        if binding.id().is_some() {
            binding.note_family_lineage_overflow(family);
        } else {
            let _ = self.unbound_lineage_overflow.fetch_update(
                Ordering::AcqRel,
                Ordering::Acquire,
                |value| Some(value.saturating_add(1)),
            );
        }
    }
}

impl ObservationIngress {
    /// Inspects every bounded prefix, including bound work behind unbound work.
    /// Contention cannot establish bound-lane quiescence. Unbound evidence stays
    /// in its original ingress and is never upgraded to a future capture.
    pub(crate) fn take_bound_losses(&self) -> BoundLossDrain {
        let mut drained = BoundLossDrain {
            items: Vec::new(),
            contended: false,
            poisoned_families: 0,
        };
        for partition in self.partitions.iter() {
            let bit = 1_u16 << (partition.family.code() - 1);
            if partition.telemetry.poisoned.load(Ordering::Acquire) {
                drained.poisoned_families |= bit;
            }
            let mut losses = match partition.telemetry.losses.try_lock() {
                Ok(losses) => losses,
                Err(TryLockError::Poisoned(error)) => {
                    partition.telemetry.poisoned.store(true, Ordering::Release);
                    drained.poisoned_families |= bit;
                    error.into_inner()
                }
                Err(TryLockError::WouldBlock) => {
                    drained.contended = true;
                    continue;
                }
            };
            for _ in 0..losses.len() {
                let item = losses.pop_front().expect("bounded loss prefix length");
                if item.binding.id().is_some() {
                    if drained.poisoned_families & bit != 0 {
                        item.binding.note_accounting_failed(partition.family);
                    }
                    drained.items.push(item);
                } else {
                    losses.push_back(item);
                }
            }
        }
        drained
    }
}
