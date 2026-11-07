use std::{
    fs,
    path::PathBuf,
    sync::{
        Arc,
        mpsc::{SyncSender, sync_channel},
    },
    thread::{self, JoinHandle},
};

use v2_market_observation::ObservationFamily;
use v2_runtime_core::SharedSettingsSnapshot;

use super::{
    BaseCaptureRunId, RecorderMessage, RecorderStatus, acquire_lease, manifest::run_worker,
};

#[cfg(any(test, feature = "continuation-file-test-support"))]
use super::RecorderTestGate;

type FamilyStart = Result<(SyncSender<RecorderMessage>, JoinHandle<Result<(), String>>), String>;

#[allow(clippy::too_many_arguments)]
pub(super) fn start_family(
    root: PathBuf,
    family: ObservationFamily,
    settings: SharedSettingsSnapshot,
    base_capture_run_id: BaseCaptureRunId,
    status: Arc<RecorderStatus>,
    segment_records: usize,
    retention_segments: usize,
    #[cfg(any(test, feature = "continuation-file-test-support"))] gate: Option<RecorderTestGate>,
) -> FamilyStart {
    if !status.begin_start() {
        return Err("observation family lifecycle is not restartable".to_owned());
    }
    let started = (|| {
        fs::create_dir_all(&root).map_err(|error| error.to_string())?;
        let lease = acquire_lease(&root)?;
        let (sender, receiver) = sync_channel(status.capacity);
        let worker_status = Arc::clone(&status);
        let handle = thread::Builder::new()
            .name(format!("v2-observation-recorder-{}", family.code()))
            .spawn(move || {
                let result = run_worker(
                    receiver,
                    root,
                    lease,
                    family,
                    settings,
                    base_capture_run_id,
                    Arc::clone(&worker_status),
                    segment_records,
                    retention_segments,
                    #[cfg(any(test, feature = "continuation-file-test-support"))]
                    gate,
                );
                worker_status.terminal();
                if let Err(reason) = &result {
                    if family == ObservationFamily::HistoricalOpenInterest {
                        worker_status.fail_historical_tickets();
                    }
                    worker_status.error(reason.clone());
                }
                result
            })
            .map_err(|error| error.to_string())?;
        Ok((sender, handle))
    })();
    match started {
        Ok(value) => {
            status.started();
            Ok(value)
        }
        Err(reason) => {
            status.start_failed();
            Err(reason)
        }
    }
}
