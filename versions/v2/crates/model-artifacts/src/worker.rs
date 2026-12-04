//! A single lazy persistent worker avoids thread churn and unretired stack overlap.
use std::{
    sync::{
        OnceLock,
        mpsc::{self, SyncSender},
    },
    thread,
};
use v2_analysis_contracts::ArtifactError;
type Job = Box<dyn FnOnce() + Send + 'static>;
static WORKER: OnceLock<Result<SyncSender<Job>, ArtifactError>> = OnceLock::new();
pub(crate) const IDLE_RESERVE: usize = 320 * 1024;
pub(crate) fn initialized() -> bool {
    WORKER.get().is_some_and(Result::is_ok)
}
/// Caller already holds the process-wide load reservation, so initialization is uncontended.
pub(crate) fn submit(job: Job) -> Result<(), ArtifactError> {
    let sender = WORKER
        .get_or_init(|| {
            let (tx, rx) = mpsc::sync_channel::<Job>(1);
            thread::Builder::new()
                .name("v2-artifact-load".into())
                .stack_size(256 * 1024)
                .spawn(move || {
                    while let Ok(job) = rx.recv() {
                        job();
                    }
                })
                .map_err(|_| ArtifactError::WorkerFailed)?;
            Ok(tx)
        })
        .as_ref()
        .map_err(|e| *e)?;
    sender
        .try_send(job)
        .map_err(|_| ArtifactError::WorkerFailed)
}
