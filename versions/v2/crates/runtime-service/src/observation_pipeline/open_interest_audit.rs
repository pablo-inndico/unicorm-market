use std::{
    collections::VecDeque,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering},
        mpsc::{Receiver, TryRecvError, TrySendError, sync_channel},
    },
};

use super::ingress::{IngressOutcome, gate::PublicationGate};
use v2_market_dataset::{HistoricalOpenInterestDisposition, ObservationLossLineage};

mod binding;
mod continuation;
mod fallback;
mod payload;
#[cfg(test)]
mod poison_spec;
mod row;
pub(crate) use binding::{
    CaptureBinding, CaptureBindingAuthority, CaptureBindingFailureReason, FinalizationPermit,
};
pub(crate) use row::settings_mismatch_from_row;

pub(super) struct HistoricalAuditItem {
    pub(super) disposition: Option<HistoricalOpenInterestDisposition>,
    pub(super) lineage: Option<ObservationLossLineage>,
    pub(super) binding: CaptureBinding,
}

struct AuditTelemetry {
    capacity: usize,
    depth: AtomicUsize,
    fallback_depth: AtomicUsize,
    high_water: AtomicUsize,
    accepted: AtomicU64,
    dropped: AtomicU64,
    unbound: AtomicU64,
    fallback: Mutex<VecDeque<HistoricalAuditItem>>,
    poisoned: AtomicBool,
}

#[derive(Clone)]
pub(super) struct OpenInterestAuditIngress {
    payload: Arc<payload::AuditPayload>,
    authority: CaptureBindingAuthority,
    gate: PublicationGate,
}

pub(super) struct OpenInterestAuditReceiver {
    receiver: Receiver<HistoricalAuditItem>,
    telemetry: Arc<AuditTelemetry>,
    primary_turn: bool,
}

impl OpenInterestAuditIngress {
    pub(super) fn release_probe(&self) -> crate::observation_pipeline::completion::ReleaseProbe {
        self.payload.release_probe()
    }

    #[cfg(test)]
    pub(super) fn bounded(
        capacity: usize,
        authority: CaptureBindingAuthority,
    ) -> (Self, OpenInterestAuditReceiver) {
        Self::bounded_with_gate(capacity, authority, PublicationGate::default())
    }

    pub(super) fn bounded_with_gate(
        capacity: usize,
        authority: CaptureBindingAuthority,
        gate: PublicationGate,
    ) -> (Self, OpenInterestAuditReceiver) {
        let capacity = capacity.max(1);
        let (sender, receiver) = sync_channel(capacity);
        let telemetry = Arc::new(AuditTelemetry {
            capacity,
            depth: AtomicUsize::new(0),
            fallback_depth: AtomicUsize::new(0),
            high_water: AtomicUsize::new(0),
            accepted: AtomicU64::new(0),
            dropped: AtomicU64::new(0),
            unbound: AtomicU64::new(0),
            fallback: Mutex::new(VecDeque::with_capacity(capacity)),
            poisoned: AtomicBool::new(false),
        });
        (
            Self {
                payload: payload::AuditPayload::new(sender, Arc::clone(&telemetry)),
                authority,
                gate,
            },
            OpenInterestAuditReceiver {
                receiver,
                telemetry,
                primary_turn: true,
            },
        )
    }

    pub(super) fn try_publish_settings_mismatch(
        &self,
        disposition: HistoricalOpenInterestDisposition,
        lineage: ObservationLossLineage,
    ) -> IngressOutcome {
        self.publish_external(Some(disposition), Some(lineage), true, || {})
    }

    #[cfg(test)]
    pub(super) fn try_publish_settings_mismatch_observed(
        &self,
        disposition: HistoricalOpenInterestDisposition,
        lineage: ObservationLossLineage,
        observer: impl FnOnce(),
    ) -> IngressOutcome {
        self.publish_external(Some(disposition), Some(lineage), true, observer)
    }

    #[cfg(test)]
    pub(super) fn try_publish_disposition(
        &self,
        disposition: HistoricalOpenInterestDisposition,
        lineage: Option<ObservationLossLineage>,
    ) {
        let _ = self.publish_external(Some(disposition), lineage, false, || {});
    }

    pub(super) fn try_publish_disposition_bound(
        &self,
        disposition: HistoricalOpenInterestDisposition,
        lineage: Option<ObservationLossLineage>,
        binding: CaptureBinding,
    ) {
        self.try_publish_bound(Some(disposition), lineage, binding);
    }

    pub(super) fn try_publish_lineage_bound(
        &self,
        lineage: ObservationLossLineage,
        binding: CaptureBinding,
    ) {
        self.try_publish_bound(None, Some(lineage), binding);
    }

    fn publish_external(
        &self,
        disposition: Option<HistoricalOpenInterestDisposition>,
        lineage: Option<ObservationLossLineage>,
        count_accepted: bool,
        observer: impl FnOnce(),
    ) -> IngressOutcome {
        let Some(_lease) = self.gate.try_enter() else {
            return IngressOutcome::Unavailable;
        };
        if count_accepted {
            saturating_increment(&self.telemetry.accepted);
        }
        observer();
        let binding = self.authority.bind();
        self.try_publish_bound(disposition, lineage, binding)
    }

    fn try_publish_bound(
        &self,
        disposition: Option<HistoricalOpenInterestDisposition>,
        lineage: Option<ObservationLossLineage>,
        binding: CaptureBinding,
    ) -> IngressOutcome {
        if binding.id().is_none() {
            saturating_increment(&self.telemetry.unbound);
        }
        let item = HistoricalAuditItem {
            disposition,
            lineage,
            binding,
        };
        self.telemetry.note_poisoned_binding(&item.binding);
        let depth = self.telemetry.depth.fetch_add(1, Ordering::AcqRel) + 1;
        match self.sender.try_send(item) {
            Ok(()) => {
                self.telemetry
                    .high_water
                    .fetch_max(depth, Ordering::Relaxed);
                IngressOutcome::Accepted
            }
            Err(TrySendError::Full(item) | TrySendError::Disconnected(item)) => {
                self.telemetry.depth.fetch_sub(1, Ordering::Release);
                let Some(mut fallback) = self.telemetry.fallback_guard() else {
                    self.telemetry.overflow(&item);
                    return IngressOutcome::Full;
                };
                if fallback.len() == self.telemetry.capacity {
                    self.telemetry.overflow(&item);
                    IngressOutcome::Full
                } else {
                    fallback.push_back(item);
                    self.telemetry
                        .fallback_depth
                        .fetch_add(1, Ordering::Release);
                    IngressOutcome::Accepted
                }
            }
        }
    }
}

impl OpenInterestAuditReceiver {
    pub(super) fn try_next(&mut self) -> Option<HistoricalAuditItem> {
        self.primary_turn = !self.primary_turn;
        let item = if self.primary_turn {
            self.try_primary().or_else(|| self.try_fallback())
        } else {
            self.try_fallback().or_else(|| self.try_primary())
        };
        if let Some(item) = item.as_ref() {
            self.telemetry.note_poisoned_binding(&item.binding);
        }
        item
    }

    pub(super) fn mark_poisoned_recorder(
        &self,
        recorder: Option<&v2_market_dataset::ObservationRecorderSet>,
    ) {
        if self.telemetry.poison_known()
            && let Some(recorder) = recorder
        {
            recorder.mark_accounting_failed(
                v2_market_observation::ObservationFamily::HistoricalOpenInterest,
            );
        }
    }

    fn try_primary(&self) -> Option<HistoricalAuditItem> {
        match self.receiver.try_recv() {
            Ok(item) => {
                self.telemetry.depth.fetch_sub(1, Ordering::Release);
                Some(item)
            }
            Err(TryRecvError::Empty | TryRecvError::Disconnected) => None,
        }
    }

    fn try_fallback(&self) -> Option<HistoricalAuditItem> {
        let item = self.telemetry.fallback_guard()?.pop_front();
        if item.is_some() {
            self.telemetry
                .fallback_depth
                .fetch_sub(1, Ordering::Release);
        }
        item
    }

    pub(super) fn accepted(&self) -> u64 {
        self.telemetry.accepted.load(Ordering::Acquire)
    }

    pub(super) fn dropped(&self) -> u64 {
        self.telemetry.dropped.load(Ordering::Acquire)
    }

    pub(super) fn unbound(&self) -> u64 {
        self.telemetry.unbound.load(Ordering::Acquire)
    }

    pub(super) fn pending(&self) -> usize {
        self.telemetry
            .depth
            .load(Ordering::Acquire)
            .saturating_add(self.telemetry.fallback_depth.load(Ordering::Acquire))
    }
}

fn saturating_increment(counter: &AtomicU64) {
    let _ = counter.fetch_update(Ordering::AcqRel, Ordering::Acquire, |value| {
        Some(value.saturating_add(1))
    });
}
