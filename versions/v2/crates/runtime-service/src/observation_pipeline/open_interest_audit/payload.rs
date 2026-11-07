use super::{AuditTelemetry, HistoricalAuditItem, OpenInterestAuditIngress};
use crate::observation_pipeline::completion::{ReleaseProbe, ReleaseSignal};
use std::{
    ops::Deref,
    sync::{Arc, mpsc::SyncSender},
};

/// Safe explicit field teardown. Live fields remain Some until final Drop.
pub(super) struct Owned<T>(Option<T>);

impl<T> Deref for Owned<T> {
    type Target = T;
    fn deref(&self) -> &T {
        self.0.as_ref().expect("live audit payload field")
    }
}

pub(in crate::observation_pipeline) struct AuditPayload {
    pub(super) sender: Owned<SyncSender<HistoricalAuditItem>>,
    pub(super) telemetry: Owned<Arc<AuditTelemetry>>,
    probe: ReleaseProbe,
    signal: Option<ReleaseSignal>,
}

impl AuditPayload {
    pub(super) fn new(
        sender: SyncSender<HistoricalAuditItem>,
        telemetry: Arc<AuditTelemetry>,
    ) -> Arc<Self> {
        let (probe, signal) = ReleaseProbe::pair();
        Arc::new(Self {
            sender: Owned(Some(sender)),
            telemetry: Owned(Some(telemetry)),
            probe,
            signal: Some(signal),
        })
    }
    pub(super) fn release_probe(&self) -> ReleaseProbe {
        self.probe.clone()
    }
}

impl Deref for OpenInterestAuditIngress {
    type Target = AuditPayload;
    fn deref(&self) -> &AuditPayload {
        &self.payload
    }
}

impl Drop for AuditPayload {
    fn drop(&mut self) {
        drop(self.sender.0.take());
        drop(self.telemetry.0.take());
        // Actual owner join additionally covers the noncloneable receiver's
        // telemetry reference. Unwind cannot publish this source-side fence.
        if let Some(signal) = self.signal.take() {
            signal.publish_after_teardown();
        }
    }
}

#[cfg(test)]
#[path = "payload_spec.rs"]
mod spec;
