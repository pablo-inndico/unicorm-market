use std::{
    sync::{Arc, TryLockError},
    thread::{self, JoinHandle},
};

use v2_market_dataset::{BaseCaptureRunId, RpiDepthRecorder, RpiDepthRecorderConfig};
use v2_runtime_core::SharedSettingsSnapshot;

use super::rpi_depth_recorder::RpiDepthRecorderLink;

const RPI_RECORDER_BYTE_CAPACITY: usize = 8 * 1024 * 1024;
const RPI_SEGMENT_MAX_BYTES: usize = 2 * 1024 * 1024;

pub(super) struct ActiveRecorder {
    pub(super) settings: SharedSettingsSnapshot,
    pub(super) base: BaseCaptureRunId,
    pub(super) recorder: RpiDepthRecorder,
}

pub(super) type StartHandle = JoinHandle<Result<ActiveRecorder, String>>;
pub(super) type CloseHandle = JoinHandle<Result<(), String>>;

impl RpiDepthRecorderLink {
    pub(super) fn tick(&mut self, settings: &SharedSettingsSnapshot) {
        self.reap_close();
        self.reap_start(settings);
        if self.context.bypass {
            return;
        }
        let enabled = settings
            .candidate()
            .observation_policy
            .companion_recording_enabled;
        let base = self.base_identity(settings);
        let active_is_current = self.active.as_ref().is_some_and(|active| {
            Arc::ptr_eq(&active.settings, settings)
                && match &base {
                    BaseIdentity::Ready(value) => *value == active.base,
                    BaseIdentity::Contended => true,
                    BaseIdentity::Unavailable => false,
                }
        });
        if self.active.is_some() && (!enabled || !active_is_current) {
            self.retire_active();
        }
        if !enabled || self.active.is_some() || self.starting.is_some() || self.closing.is_some() {
            return;
        }
        let BaseIdentity::Ready(base) = base else {
            return;
        };
        self.start_recorder(settings.clone(), base);
    }

    pub(super) fn shutdown(&mut self) {
        self.retire_active();
        if let Some(starting) = self.starting.take() {
            if let Ok(Ok(active)) = starting.join() {
                let _ = active.recorder.close();
            }
        }
        if let Some(closing) = self.closing.take() {
            let _ = closing.join();
        }
    }

    fn start_recorder(&mut self, settings: SharedSettingsSnapshot, base: BaseCaptureRunId) {
        let root = self.context.root.clone();
        let config = recorder_config(&settings);
        self.starting = thread::Builder::new()
            .name("v2-rpi-recorder-start".to_owned())
            .spawn(move || {
                let recorder =
                    RpiDepthRecorder::start(root, settings.clone(), base.clone(), config)?;
                Ok(ActiveRecorder {
                    settings,
                    base,
                    recorder,
                })
            })
            .ok();
    }

    fn reap_start(&mut self, settings: &SharedSettingsSnapshot) {
        if !self.starting.as_ref().is_some_and(JoinHandle::is_finished) {
            return;
        }
        let result = self.starting.take().and_then(|handle| handle.join().ok());
        match result {
            Some(Ok(active)) if Arc::ptr_eq(&active.settings, settings) => {
                self.active = Some(active);
                self.last_generation = None;
                self.last_metadata = None;
            }
            Some(Ok(active)) => self.close_detached(active),
            Some(Err(_)) | None => {}
        }
    }

    fn reap_close(&mut self) {
        if self.closing.as_ref().is_some_and(JoinHandle::is_finished) {
            if let Some(handle) = self.closing.take() {
                let _ = handle.join();
            }
        }
    }

    fn retire_active(&mut self) {
        if self.closing.is_none() {
            if let Some(active) = self.active.take() {
                self.last_generation = None;
                self.last_metadata = None;
                self.close_detached(active);
            }
        }
    }

    fn close_detached(&mut self, active: ActiveRecorder) {
        self.closing = thread::Builder::new()
            .name("v2-rpi-recorder-close".to_owned())
            .spawn(move || active.recorder.close())
            .ok();
    }

    fn base_identity(&self, settings: &SharedSettingsSnapshot) -> BaseIdentity {
        let Some(status) = self.context.base_status.as_ref() else {
            return BaseIdentity::Unavailable;
        };
        let status = match status.try_read() {
            Ok(status) => status,
            Err(TryLockError::WouldBlock) => return BaseIdentity::Contended,
            Err(TryLockError::Poisoned(_)) => return BaseIdentity::Unavailable,
        };
        if status.source_revision != settings.revision()
            || status.source_fingerprint != settings.fingerprint()
            || status.capture_run_id.is_empty()
            || status.last_error.is_some()
        {
            return BaseIdentity::Unavailable;
        }
        BaseCaptureRunId::new(status.capture_run_id.clone())
            .map(BaseIdentity::Ready)
            .unwrap_or(BaseIdentity::Unavailable)
    }
}

impl Drop for RpiDepthRecorderLink {
    fn drop(&mut self) {
        let active = self.active.take();
        let starting = self.starting.take();
        let closing = self.closing.take();
        if active.is_none() && starting.is_none() && closing.is_none() {
            return;
        }
        let _ = thread::Builder::new()
            .name("v2-rpi-recorder-detached-close".to_owned())
            .spawn(move || {
                if let Some(active) = active {
                    let _ = active.recorder.close();
                }
                if let Some(starting) = starting {
                    if let Ok(Ok(active)) = starting.join() {
                        let _ = active.recorder.close();
                    }
                }
                if let Some(closing) = closing {
                    let _ = closing.join();
                }
            });
    }
}

enum BaseIdentity {
    Ready(BaseCaptureRunId),
    Contended,
    Unavailable,
}

fn recorder_config(settings: &SharedSettingsSnapshot) -> RpiDepthRecorderConfig {
    let policy = &settings.candidate().observation_policy;
    RpiDepthRecorderConfig {
        item_capacity: policy.depth_queue_capacity,
        byte_capacity: RPI_RECORDER_BYTE_CAPACITY,
        segment_max_bytes: RPI_SEGMENT_MAX_BYTES,
        retention_segments: settings.candidate().dataset_policy.retention_segments,
        loss_lineage_capacity: policy.loss_lineage_capacity,
    }
}

#[cfg(test)]
#[path = "rpi_depth_recorder_lifecycle_spec.rs"]
mod spec;

#[cfg(test)]
#[path = "rpi_depth_recorder_contention_spec.rs"]
mod contention_spec;

#[cfg(test)]
#[path = "rpi_depth_recorder_batch_spec.rs"]
mod batch_spec;
