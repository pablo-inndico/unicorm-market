use std::{
    path::PathBuf,
    sync::{Arc, RwLock},
};

use v2_market_dataset::{
    DatasetRecorderStatus, RpiDepthGenerationMetadata, RpiDepthGenerationReason,
    RpiDepthGenerationRecord, RpiDepthQualityRecord, RpiDepthRecord, RpiDepthRecorderAdmission,
    RpiDepthRecorderPressure,
};
use v2_market_observation::{
    RpiDepthGridProvenance, RpiDepthLossLineage, RpiDepthObservation, SourceIdentity,
};
use v2_runtime_core::{InstrumentGrid, SharedSettingsSnapshot};

use super::rpi_depth_recorder_lifecycle::{ActiveRecorder, CloseHandle, StartHandle};

#[derive(Clone)]
pub(crate) struct RpiDepthRecorderContext {
    pub(super) root: PathBuf,
    pub(super) base_status: Option<Arc<RwLock<DatasetRecorderStatus>>>,
    pub(super) bypass: bool,
}

impl RpiDepthRecorderContext {
    pub(super) fn linked(
        root: PathBuf,
        base_status: Option<Arc<RwLock<DatasetRecorderStatus>>>,
    ) -> Self {
        Self {
            root,
            base_status,
            bypass: false,
        }
    }

    #[cfg(test)]
    pub(super) fn bypassed() -> Self {
        Self {
            root: PathBuf::new(),
            base_status: None,
            bypass: true,
        }
    }
}

pub(super) struct RpiDepthRecorderLink {
    pub(super) context: RpiDepthRecorderContext,
    pub(super) active: Option<ActiveRecorder>,
    pub(super) starting: Option<StartHandle>,
    pub(super) closing: Option<CloseHandle>,
    pub(super) last_generation: Option<u64>,
    pub(super) last_metadata: Option<RpiDepthGenerationMetadata>,
}

impl RpiDepthRecorderLink {
    pub(super) fn new(context: RpiDepthRecorderContext) -> Self {
        Self {
            context,
            active: None,
            starting: None,
            closing: None,
            last_generation: None,
            last_metadata: None,
        }
    }

    pub(super) fn ready(&self, settings: &SharedSettingsSnapshot) -> bool {
        self.context.bypass
            || !settings
                .candidate()
                .observation_policy
                .companion_recording_enabled
            || self
                .active
                .as_ref()
                .is_some_and(|active| Arc::ptr_eq(&active.settings, settings))
    }

    pub(super) fn pressure(&self) -> Option<RpiDepthRecorderPressure> {
        self.active
            .as_ref()
            .map(|active| active.recorder.pressure())
    }

    pub(super) fn record_observation(
        &mut self,
        observation: RpiDepthObservation,
        settings: &SharedSettingsSnapshot,
    ) -> bool {
        if self.context.bypass {
            return true;
        }
        let identity = observation.identity();
        let transition_time_us = match &observation {
            RpiDepthObservation::Snapshot(value) => value.admission_time_us,
            RpiDepthObservation::Delta(value) => value.admission_time_us,
        };
        let Some((grid, provenance)) = observation.grid_metadata() else {
            return false;
        };
        if !self.ensure_generation(identity, grid, provenance, transition_time_us, settings) {
            return false;
        }
        self.admit(RpiDepthRecord::Observation(observation), settings)
    }

    pub(super) fn record_loss(
        &mut self,
        loss: RpiDepthLossLineage,
        identity: SourceIdentity,
        grid: InstrumentGrid,
        provenance: RpiDepthGridProvenance,
        settings: &SharedSettingsSnapshot,
    ) -> bool {
        if self.context.bypass {
            return true;
        }
        if identity.source_generation != loss.source_generation
            || !self.ensure_generation(identity, grid, provenance, loss.admission_time_us, settings)
        {
            return false;
        }
        self.admit(RpiDepthRecord::Loss(loss), settings)
    }

    pub(super) fn record_observation_loss(
        &mut self,
        loss: RpiDepthLossLineage,
        observation: &RpiDepthObservation,
        settings: &SharedSettingsSnapshot,
    ) -> bool {
        observation
            .grid_metadata()
            .is_some_and(|(grid, provenance)| {
                self.record_loss(loss, observation.identity(), grid, provenance, settings)
            })
    }

    pub(super) fn record_quality(
        &mut self,
        quality: RpiDepthQualityRecord,
        settings: &SharedSettingsSnapshot,
    ) -> bool {
        self.context.bypass || self.admit(RpiDepthRecord::Quality(quality), settings)
    }

    fn ensure_generation(
        &mut self,
        identity: SourceIdentity,
        grid: InstrumentGrid,
        provenance: RpiDepthGridProvenance,
        transition_time_us: u64,
        settings: &SharedSettingsSnapshot,
    ) -> bool {
        let generation = identity.source_generation;
        let metadata = RpiDepthGenerationMetadata::Exact { grid, provenance };
        if self.last_generation == Some(generation) {
            return self.last_metadata == Some(metadata);
        }
        let previous_generation = self.last_generation;
        let record = RpiDepthRecord::Generation(RpiDepthGenerationRecord {
            identity,
            previous_generation,
            transition_time_us,
            reason: if previous_generation.is_some() {
                RpiDepthGenerationReason::Recovery
            } else {
                RpiDepthGenerationReason::Started
            },
            metadata,
        });
        if self.admit(record, settings) {
            self.last_generation = Some(generation);
            self.last_metadata = Some(metadata);
            true
        } else {
            false
        }
    }

    fn admit(&mut self, record: RpiDepthRecord, settings: &SharedSettingsSnapshot) -> bool {
        if !settings
            .candidate()
            .observation_policy
            .companion_recording_enabled
        {
            return true;
        }
        let Some(active) = self.active.as_ref() else {
            return false;
        };
        matches!(
            active.recorder.try_record(record, settings.clone()),
            RpiDepthRecorderAdmission::Accepted
        )
    }
}
