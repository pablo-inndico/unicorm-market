use super::FamilySender;
use crate::observation_pipeline::completion::{ReleaseProbe, ReleaseSignal};
use std::{ops::Deref, sync::Arc};

/// Source-side owner. Actual owner join additionally covers the noncloneable
/// receivers and their shared telemetry. No weak-count release shortcut.
pub(super) struct IngressPayload {
    partitions: Box<[FamilySender]>,
    probe: ReleaseProbe,
    signal: Option<ReleaseSignal>,
    #[cfg(test)]
    before_teardown: std::sync::OnceLock<(
        Arc<std::sync::atomic::AtomicBool>,
        Arc<std::sync::atomic::AtomicBool>,
    )>,
}

impl IngressPayload {
    pub(super) fn new(partitions: Vec<FamilySender>) -> Arc<Self> {
        let (probe, signal) = ReleaseProbe::pair();
        Arc::new(Self {
            partitions: partitions.into_boxed_slice(),
            probe,
            signal: Some(signal),
            #[cfg(test)]
            before_teardown: std::sync::OnceLock::new(),
        })
    }
    pub(super) fn release_probe(&self) -> ReleaseProbe {
        self.probe.clone()
    }
}

impl Deref for IngressPayload {
    type Target = [FamilySender];
    fn deref(&self) -> &Self::Target {
        &self.partitions
    }
}

impl Drop for IngressPayload {
    fn drop(&mut self) {
        #[cfg(test)]
        if let Some((entered, release)) = self.before_teardown.get() {
            entered.store(true, std::sync::atomic::Ordering::Release);
            while !release.load(std::sync::atomic::Ordering::Acquire) {
                std::thread::yield_now();
            }
        }
        drop(std::mem::take(&mut self.partitions));
        // If a destructor unwinds, this signal remains false. Actual native
        // owner join is still required to cover every receiver allocation.
        if let Some(signal) = self.signal.take() {
            signal.publish_after_teardown();
        }
    }
}

#[cfg(test)]
impl super::ObservationIngress {
    pub(crate) fn observe_final_drop_for_test(
        &self,
        entered: Arc<std::sync::atomic::AtomicBool>,
        release: Arc<std::sync::atomic::AtomicBool>,
    ) {
        self.partitions
            .before_teardown
            .set((entered, release))
            .expect("one final-drop hook");
    }
}

#[cfg(test)]
#[path = "payload_spec.rs"]
mod spec;
