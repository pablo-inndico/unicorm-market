use std::{
    mem::size_of,
    path::{Path, PathBuf},
    sync::{Arc, mpsc::TrySendError},
    thread::JoinHandle,
};

use v2_runtime_core::SharedSettingsSnapshot;

use super::{
    RpiDepthRecord, RpiDepthRecorderLossCause, encode_rpi_depth_row, manifest, record_identity,
    record_lineage,
    writer_state::{RecorderMessage, RecorderState, ReservationFailure},
    writer_worker::spawn_writer,
};
use crate::observation::{BaseCaptureRunId, acquire_lease};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RpiDepthRecorderAdmission {
    Accepted,
    Full,
    Disconnected,
    StaleSettings,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct RpiDepthRecorderConfig {
    pub item_capacity: usize,
    pub byte_capacity: usize,
    pub segment_max_bytes: usize,
    pub retention_segments: usize,
    pub loss_lineage_capacity: usize,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RpiDepthRecorderStatus {
    pub available: bool,
    pub item_capacity: usize,
    pub byte_capacity: usize,
    pub depth: usize,
    pub high_water: usize,
    pub retained_bytes: usize,
    pub byte_high_water: usize,
    pub drops: u64,
    pub lineage_overflow: u64,
    pub segments: u64,
    pub records: u64,
    pub complete: bool,
    pub last_error: Option<String>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct RpiDepthRecorderPressure {
    pub available: bool,
    pub item_capacity: usize,
    pub byte_capacity: usize,
    pub depth: usize,
    pub high_water: usize,
    pub retained_bytes: usize,
    pub byte_high_water: usize,
    pub drops: u64,
    pub lineage_overflow: u64,
    pub segments: u64,
    pub records: u64,
}

pub struct RpiDepthRecorder {
    sender: Option<std::sync::mpsc::SyncSender<RecorderMessage>>,
    worker: Option<JoinHandle<Result<(), String>>>,
    settings: SharedSettingsSnapshot,
    state: Arc<RecorderState>,
}

impl RpiDepthRecorder {
    pub fn start(
        root: PathBuf,
        settings: SharedSettingsSnapshot,
        base: BaseCaptureRunId,
        config: RpiDepthRecorderConfig,
    ) -> Result<Self, String> {
        Self::start_internal(
            root,
            settings,
            base,
            config,
            #[cfg(test)]
            None,
        )
    }

    #[cfg(test)]
    pub(crate) fn start_with_blocked_worker(
        root: PathBuf,
        settings: SharedSettingsSnapshot,
        base: BaseCaptureRunId,
        config: RpiDepthRecorderConfig,
    ) -> Result<(Self, crate::observation::RecorderTestGate), String> {
        let gate = crate::observation::RecorderTestGate::blocked();
        let recorder = Self::start_internal(root, settings, base, config, Some(gate.clone()))?;
        Ok((recorder, gate))
    }

    fn start_internal(
        root: PathBuf,
        settings: SharedSettingsSnapshot,
        base: BaseCaptureRunId,
        config: RpiDepthRecorderConfig,
        #[cfg(test)] gate: Option<crate::observation::RecorderTestGate>,
    ) -> Result<Self, String> {
        validate_config(config)?;
        let family =
            manifest::family_root(&root, settings.revision(), settings.fingerprint(), &base);
        std::fs::create_dir_all(&family).map_err(|error| error.to_string())?;
        let lease = acquire_lease(&family)?;
        let state = Arc::new(RecorderState::new(config));
        let (sender, worker) = spawn_writer(
            family,
            lease,
            settings.clone(),
            base,
            Arc::clone(&state),
            #[cfg(test)]
            gate,
        )?;
        Ok(Self {
            sender: Some(sender),
            worker: Some(worker),
            settings,
            state,
        })
    }

    #[must_use]
    pub fn family_root(
        root: &Path,
        revision: u64,
        fingerprint: u64,
        base: &BaseCaptureRunId,
    ) -> PathBuf {
        manifest::family_root(root, revision, fingerprint, base)
    }

    pub fn try_record(
        &self,
        record: RpiDepthRecord,
        settings: SharedSettingsSnapshot,
    ) -> RpiDepthRecorderAdmission {
        let lineage = record_lineage(&record);
        if !Arc::ptr_eq(&settings, &self.settings)
            || record_identity(&record).is_some_and(|identity| {
                identity.settings_revision != settings.revision()
                    || identity.settings_fingerprint != settings.fingerprint()
            })
        {
            self.state
                .lose(lineage, RpiDepthRecorderLossCause::StaleSettings);
            return RpiDepthRecorderAdmission::StaleSettings;
        }
        let row = match encode_rpi_depth_row(&record) {
            Ok(value) => value,
            Err(_) => return self.reject(lineage, RpiDepthRecorderLossCause::ByteLimit),
        };
        let charge = row
            .capacity()
            .saturating_add(size_of::<RecorderMessage>())
            .saturating_add(4);
        if 16 + 4 + row.len() > self.state.config().segment_max_bytes {
            return self.reject(lineage, RpiDepthRecorderLossCause::ByteLimit);
        }
        match self.state.reserve(charge) {
            Err(ReservationFailure::Item) => {
                return self.reject(lineage, RpiDepthRecorderLossCause::ItemLimit);
            }
            Err(ReservationFailure::Byte) => {
                return self.reject(lineage, RpiDepthRecorderLossCause::ByteLimit);
            }
            Ok(()) => {}
        }
        let message = RecorderMessage {
            row,
            charge,
            admission_time_us: lineage.admission_time_us,
            flush_before: matches!(record, RpiDepthRecord::Generation(_)),
        };
        let Some(sender) = &self.sender else {
            self.state.release(charge, 1);
            return self.reject(lineage, RpiDepthRecorderLossCause::Disconnected);
        };
        match sender.try_send(message) {
            Ok(()) => RpiDepthRecorderAdmission::Accepted,
            Err(TrySendError::Full(message)) => {
                self.state.release(message.charge, 1);
                self.reject(lineage, RpiDepthRecorderLossCause::ItemLimit)
            }
            Err(TrySendError::Disconnected(message)) => {
                self.state.release(message.charge, 1);
                self.reject(lineage, RpiDepthRecorderLossCause::Disconnected)
            }
        }
    }

    fn reject(
        &self,
        lineage: v2_market_observation::RpiDepthLossLineage,
        cause: RpiDepthRecorderLossCause,
    ) -> RpiDepthRecorderAdmission {
        self.state.lose(lineage, cause);
        match cause {
            RpiDepthRecorderLossCause::Disconnected => RpiDepthRecorderAdmission::Disconnected,
            RpiDepthRecorderLossCause::StaleSettings => RpiDepthRecorderAdmission::StaleSettings,
            _ => RpiDepthRecorderAdmission::Full,
        }
    }

    #[must_use]
    pub fn status(&self) -> RpiDepthRecorderStatus {
        self.state.status(self.sender.is_some())
    }

    #[must_use]
    pub fn pressure(&self) -> RpiDepthRecorderPressure {
        self.state.pressure(self.sender.is_some())
    }

    pub fn close(mut self) -> Result<(), String> {
        self.shutdown()
    }

    fn shutdown(&mut self) -> Result<(), String> {
        self.sender.take();
        match self.worker.take() {
            Some(worker) => worker
                .join()
                .map_err(|_| "RPI recorder worker panicked".to_owned())?,
            None => Ok(()),
        }
    }
}

impl Drop for RpiDepthRecorder {
    fn drop(&mut self) {
        let _ = self.shutdown();
    }
}

fn validate_config(value: RpiDepthRecorderConfig) -> Result<(), String> {
    if value.item_capacity == 0
        || value.byte_capacity == 0
        || value.segment_max_bytes < 21
        || value.retention_segments == 0
        || value.loss_lineage_capacity == 0
    {
        Err("invalid RPI recorder bounds".to_owned())
    } else {
        Ok(())
    }
}
