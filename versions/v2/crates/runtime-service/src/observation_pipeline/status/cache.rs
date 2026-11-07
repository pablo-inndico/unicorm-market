use super::HistoricalDatasetMetadata;
use std::sync::{
    Arc, RwLock,
    atomic::{AtomicU64, Ordering},
};
use v2_market_observation::ObservationSnapshot;

struct Published {
    epoch: u64,
    snapshot: Arc<ObservationSnapshot>,
    history_dataset: Option<HistoricalDatasetMetadata>,
}

/// Cloning a writer preserves its immutable activation capability. A replacement
/// cannot stamp an old actor's snapshot into its new generation.
#[derive(Clone)]
pub(in crate::observation_pipeline) struct ObservationCache {
    snapshot: Arc<RwLock<Option<Published>>>,
    current: Arc<AtomicU64>,
    writer_epoch: u64,
    #[cfg(test)]
    probe: Option<Arc<super::super::publication_probe::PublicationProbe>>,
}

#[derive(Clone)]
pub(in crate::observation_pipeline) struct ObservationPublication {
    pub(in crate::observation_pipeline) snapshot: Arc<ObservationSnapshot>,
    pub(in crate::observation_pipeline) history_dataset: Option<HistoricalDatasetMetadata>,
}

impl ObservationPublication {
    /// The whole composite is accepted or delayed; metadata cannot be dropped
    /// to disguise a foreign Settings authority as a legacy publication.
    pub(in crate::observation_pipeline) fn matches_settings(
        &self,
        settings: &v2_runtime_core::SharedSettingsSnapshot,
    ) -> bool {
        self.snapshot.settings_revision == settings.revision()
            && self.snapshot.settings_fingerprint == settings.fingerprint()
            && self
                .history_dataset
                .as_ref()
                .is_none_or(|metadata| Arc::ptr_eq(&metadata.settings, settings))
    }
}

pub(in crate::observation_pipeline) enum ObservationPublicationRead {
    Ready(Option<ObservationPublication>),
    Delayed,
}

#[cfg(test)]
pub(in crate::observation_pipeline) enum ObservationCacheRead {
    Ready(Option<Arc<ObservationSnapshot>>),
    Delayed,
}

impl ObservationCache {
    pub(in crate::observation_pipeline) fn new() -> Self {
        Self {
            snapshot: Arc::new(RwLock::new(None)),
            current: Arc::new(AtomicU64::new(0)),
            writer_epoch: 0,
            #[cfg(test)]
            probe: None,
        }
    }

    /// Called under exclusive plan ownership. Epoch zero is disabled/test-only;
    /// activation allocates never-reused positive epochs before spawning.
    pub(in crate::observation_pipeline) fn begin_activation(&self, epoch: u64) -> Self {
        self.current.store(epoch, Ordering::Release);
        Self {
            snapshot: self.snapshot.clone(),
            current: self.current.clone(),
            writer_epoch: epoch,
            #[cfg(test)]
            probe: self.probe.clone(),
        }
    }

    /// The production disabled epoch publishes an empty snapshot without metadata.
    pub(in crate::observation_pipeline) fn publish(
        &self,
        snapshot: Arc<ObservationSnapshot>,
    ) -> bool {
        self.publish_with_metadata(snapshot, None)
    }

    pub(in crate::observation_pipeline) fn publish_with_metadata(
        &self,
        snapshot: Arc<ObservationSnapshot>,
        history_dataset: Option<HistoricalDatasetMetadata>,
    ) -> bool {
        #[cfg(test)]
        if let Some(probe) = self.probe.as_ref() {
            probe.attempt(self.writer_epoch, &snapshot);
        }
        if self.current.load(Ordering::Acquire) != self.writer_epoch {
            return false;
        }
        let Ok(mut target) = self.snapshot.try_write() else {
            return false;
        };
        if self.current.load(Ordering::Acquire) != self.writer_epoch {
            return false;
        }
        *target = Some(Published {
            epoch: self.writer_epoch,
            snapshot,
            history_dataset,
        });
        #[cfg(test)]
        {
            drop(target);
            if let Some(probe) = self.probe.as_ref() {
                probe.published(self.writer_epoch);
            }
        }
        true
    }

    #[cfg(test)]
    pub(in crate::observation_pipeline) fn try_read_for(&self, epoch: u64) -> ObservationCacheRead {
        match self.try_read_publication_for(epoch) {
            ObservationPublicationRead::Ready(value) => {
                ObservationCacheRead::Ready(value.map(|p| p.snapshot))
            }
            ObservationPublicationRead::Delayed => ObservationCacheRead::Delayed,
        }
    }

    pub(in crate::observation_pipeline) fn try_read_publication_for(
        &self,
        epoch: u64,
    ) -> ObservationPublicationRead {
        if self.current.load(Ordering::Acquire) != epoch {
            return ObservationPublicationRead::Delayed;
        }
        let Ok(value) = self.snapshot.try_read() else {
            return ObservationPublicationRead::Delayed;
        };
        if self.current.load(Ordering::Acquire) != epoch {
            return ObservationPublicationRead::Delayed;
        }
        match value.as_ref() {
            Some(value) if value.epoch == epoch => {
                ObservationPublicationRead::Ready(Some(ObservationPublication {
                    snapshot: value.snapshot.clone(),
                    history_dataset: value.history_dataset.clone(),
                }))
            }
            Some(_) => ObservationPublicationRead::Delayed,
            None => ObservationPublicationRead::Ready(None),
        }
    }

    #[cfg(test)]
    pub(in crate::observation_pipeline) fn try_read(&self) -> ObservationCacheRead {
        let Ok(value) = self.snapshot.try_read() else {
            return ObservationCacheRead::Delayed;
        };
        match value.as_ref() {
            Some(value) if value.epoch == self.current.load(Ordering::Acquire) => {
                ObservationCacheRead::Ready(Some(value.snapshot.clone()))
            }
            Some(_) => ObservationCacheRead::Delayed,
            None => ObservationCacheRead::Ready(None),
        }
    }

    #[cfg(test)]
    pub(in crate::observation_pipeline) fn try_snapshot(&self) -> Option<Arc<ObservationSnapshot>> {
        match self.try_read() {
            ObservationCacheRead::Ready(snapshot) => snapshot,
            ObservationCacheRead::Delayed => None,
        }
    }

    #[cfg(test)]
    pub(in crate::observation_pipeline) fn attach_probe(
        &mut self,
        settings: v2_runtime_core::SharedSettingsSnapshot,
    ) -> Option<Arc<super::super::publication_probe::PublicationProbe>> {
        if self.probe.is_some()
            || Arc::strong_count(&self.snapshot) != 1
            || Arc::strong_count(&self.current) != 1
        {
            return None;
        }
        let probe = Arc::new(super::super::publication_probe::PublicationProbe::new(
            settings,
        ));
        self.probe = Some(probe.clone());
        Some(probe)
    }

    #[cfg(test)]
    pub(in crate::observation_pipeline) fn probe_for_test(
        &self,
    ) -> Option<Arc<super::super::publication_probe::PublicationProbe>> {
        self.probe.clone()
    }

    #[cfg(test)]
    pub(in crate::observation_pipeline) fn note_ordinary_for_test(
        &self,
        settings: &v2_runtime_core::SharedSettingsSnapshot,
        clock: &Option<v2_market_observation::continuation::ProcessingClock>,
    ) {
        if let Some(probe) = self.probe.as_ref() {
            let fence = clock.as_ref().and_then(|c| c.current_fence().ok());
            probe.ordinary(self.writer_epoch, settings, fence);
        }
    }

    #[cfg(test)]
    pub(in crate::observation_pipeline) fn with_read_lock_for_test<T>(
        &self,
        operation: impl FnOnce() -> T,
    ) -> T {
        let _guard = self.snapshot.read().expect("controlled cache reader");
        operation()
    }

    #[cfg(test)]
    pub(in crate::observation_pipeline) fn with_write_lock<T>(
        &self,
        operation: impl FnOnce() -> T,
    ) -> T {
        let _guard = self.snapshot.write().expect("observation cache test lock");
        operation()
    }
}

#[cfg(test)]
#[path = "cache_spec.rs"]
mod spec;
