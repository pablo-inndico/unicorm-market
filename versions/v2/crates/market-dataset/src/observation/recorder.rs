use std::{
    fs,
    path::{Path, PathBuf},
    sync::{Arc, RwLock, mpsc::SyncSender},
    thread::JoinHandle,
};

use v2_market_observation::ObservationFamily;
use v2_runtime_core::SharedSettingsSnapshot;

use super::{
    BaseCaptureRunId, RecorderMessage, RecorderStatus, family_byte_capacity, family_capacity,
    family_enabled, family_worker::start_family,
};

mod admission;
mod shutdown;

#[cfg(any(test, feature = "continuation-file-test-support"))]
use super::RecorderTestGate;

type RecorderWorker = JoinHandle<Result<(), String>>;

pub(super) struct FamilyRecorder {
    pub(super) family: ObservationFamily,
    pub(super) lifecycle: RwLock<FamilyRecorderLifecycle>,
    pub(super) status: Arc<RecorderStatus>,
}

pub(super) struct FamilyRecorderLifecycle {
    pub(super) sender: Option<SyncSender<RecorderMessage>>,
    pub(super) handle: Option<RecorderWorker>,
}

pub struct ObservationRecorderSet {
    pub(super) families: Box<[FamilyRecorder]>,
    pub(super) settings: SharedSettingsSnapshot,
    base_capture_run_id: BaseCaptureRunId,
    root: PathBuf,
    segment_records: usize,
    retention_segments: usize,
    shutdown_progress: shutdown::ShutdownProgress,
}

impl ObservationRecorderSet {
    pub fn start(
        root: PathBuf,
        settings: SharedSettingsSnapshot,
        base_capture_run_id: BaseCaptureRunId,
        segment_records: usize,
        retention_segments: usize,
    ) -> Result<Self, String> {
        Self::start_internal(
            root,
            settings,
            base_capture_run_id,
            segment_records,
            retention_segments,
            #[cfg(any(test, feature = "continuation-file-test-support"))]
            None,
        )
    }

    #[cfg(any(test, feature = "continuation-file-test-support"))]
    /// Integration-test constructor; release its gate before closing this set.
    pub fn start_with_blocked_family(
        root: PathBuf,
        settings: SharedSettingsSnapshot,
        base_capture_run_id: BaseCaptureRunId,
        segment_records: usize,
        retention_segments: usize,
        family: ObservationFamily,
    ) -> Result<(Self, RecorderTestGate), String> {
        let gate = RecorderTestGate::blocked();
        let recorder = Self::start_internal(
            root,
            settings,
            base_capture_run_id,
            segment_records,
            retention_segments,
            Some((family, gate.clone())),
        )?;
        Ok((recorder, gate))
    }

    fn start_internal(
        root: PathBuf,
        settings: SharedSettingsSnapshot,
        base_capture_run_id: BaseCaptureRunId,
        segment_records: usize,
        retention_segments: usize,
        #[cfg(any(test, feature = "continuation-file-test-support"))] blocked: Option<(
            ObservationFamily,
            RecorderTestGate,
        )>,
    ) -> Result<Self, String> {
        if segment_records == 0 || retention_segments == 0 {
            return Err("invalid observation recorder bounds".to_owned());
        }
        fs::create_dir_all(&root).map_err(|error| error.to_string())?;
        let mut families = Vec::with_capacity(ObservationFamily::ALL.len());
        for family in ObservationFamily::ALL {
            let capacity = family_capacity(family, &settings);
            let status = Arc::new(RecorderStatus::new(
                capacity,
                settings
                    .candidate()
                    .observation_policy
                    .loss_lineage_capacity,
                family_byte_capacity(family, capacity),
                family == ObservationFamily::HistoricalOpenInterest,
            ));
            if !family_enabled(family, &settings) {
                families.push(FamilyRecorder {
                    family,
                    lifecycle: RwLock::new(FamilyRecorderLifecycle {
                        sender: None,
                        handle: None,
                    }),
                    status,
                });
                continue;
            }
            if family == ObservationFamily::ForcedLiquidation {
                admission::prepare_liquidation_status(&status);
            }
            let family_root = Self::family_root(
                &root,
                settings.revision(),
                settings.fingerprint(),
                &base_capture_run_id,
                family,
            );
            match start_family(
                family_root.clone(),
                family,
                settings.clone(),
                base_capture_run_id.clone(),
                Arc::clone(&status),
                segment_records,
                retention_segments,
                #[cfg(any(test, feature = "continuation-file-test-support"))]
                blocked
                    .as_ref()
                    .filter(|(blocked_family, _)| *blocked_family == family)
                    .map(|(_, gate)| gate.clone()),
            ) {
                Ok((sender, handle)) => families.push(FamilyRecorder {
                    family,
                    lifecycle: RwLock::new(FamilyRecorderLifecycle {
                        sender: Some(sender),
                        handle: Some(handle),
                    }),
                    status,
                }),
                Err(reason) => {
                    status.error(reason);
                    families.push(FamilyRecorder {
                        family,
                        lifecycle: RwLock::new(FamilyRecorderLifecycle {
                            sender: None,
                            handle: None,
                        }),
                        status,
                    });
                }
            }
        }
        Ok(Self {
            families: families.into_boxed_slice(),
            settings,
            base_capture_run_id,
            root,
            segment_records,
            retention_segments,
            shutdown_progress: shutdown::ShutdownProgress::default(),
        })
    }

    /// Original complete immutable Settings authority used by this recorder set.
    #[must_use]
    pub fn settings_snapshot(&self) -> &SharedSettingsSnapshot {
        &self.settings
    }

    #[must_use]
    pub fn base_capture_run_id(&self) -> &BaseCaptureRunId {
        &self.base_capture_run_id
    }

    /// Retries only a family that never obtained a worker. Running or terminal
    /// families are never recreated inside the same capture.
    pub fn try_start_missing_family(&self, family: ObservationFamily) -> Result<bool, String> {
        self.try_start_missing_family_internal(
            family,
            #[cfg(any(test, feature = "continuation-file-test-support"))]
            None,
            #[cfg(test)]
            || {},
        )
    }

    pub(super) fn try_start_missing_family_internal(
        &self,
        family: ObservationFamily,
        #[cfg(any(test, feature = "continuation-file-test-support"))] gate: Option<
            RecorderTestGate,
        >,
        #[cfg(test)] after_start: impl FnOnce(),
    ) -> Result<bool, String> {
        if self.shutdown_progress.started {
            return Ok(false);
        }
        let recorder = &self.families[usize::from(family.code() - 1)];
        let Ok(mut lifecycle) = recorder.lifecycle.try_write() else {
            return Ok(false);
        };
        if recorder.status.lifecycle() != super::ObservationRecorderLifecycle::NeverStarted
            || lifecycle.sender.is_some()
            || lifecycle.handle.is_some()
        {
            return Ok(false);
        }
        if !recorder.status.clear_error() {
            return Ok(false);
        }
        let family_root = Self::family_root(
            &self.root,
            self.settings.revision(),
            self.settings.fingerprint(),
            &self.base_capture_run_id,
            family,
        );
        let started = start_family(
            family_root,
            family,
            self.settings.clone(),
            self.base_capture_run_id.clone(),
            Arc::clone(&recorder.status),
            self.segment_records,
            self.retention_segments,
            #[cfg(any(test, feature = "continuation-file-test-support"))]
            gate,
        );
        let (sender, handle) = match started {
            Ok(value) => value,
            Err(reason) => {
                recorder.status.error(reason.clone());
                return Err(reason);
            }
        };
        lifecycle.sender = Some(sender);
        lifecycle.handle = Some(handle);
        #[cfg(test)]
        after_start();
        Ok(true)
    }

    #[must_use]
    pub fn family_root(
        root: &Path,
        revision: u64,
        fingerprint: u64,
        base_capture_run_id: &BaseCaptureRunId,
        family: ObservationFamily,
    ) -> PathBuf {
        root.join(format!("settings-{revision}-{fingerprint:016x}"))
            .join(format!("base-{}", base_capture_run_id.as_str()))
            .join(format!("family-{:02}", family.code()))
    }

    pub fn close(mut self) -> Result<(), String> {
        self.close_in_place()
    }
}

impl Drop for ObservationRecorderSet {
    fn drop(&mut self) {
        let _ = self.shutdown();
    }
}
