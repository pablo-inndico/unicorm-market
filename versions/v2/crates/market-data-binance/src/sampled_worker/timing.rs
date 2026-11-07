//! Exact existing sampled timing helpers; no policy or deadline change.
use super::{
    SampledWorkerPolicy, SampledWorkerStatus,
    status::{bounded_retry_delay, micros, update_status},
};
use std::{sync::Mutex, time::Duration};
use tokio::sync::watch;
pub(super) async fn wait_retry(
    policy: &SampledWorkerPolicy,
    failures: u32,
    cancellation: &mut watch::Receiver<bool>,
    status: &Mutex<SampledWorkerStatus>,
) -> bool {
    let delay = bounded_retry_delay(policy.recovery_backoff(), failures);
    update_status(status, |status| status.backoff_us = micros(delay));
    wait(delay, cancellation).await
}

pub(super) async fn wait(delay: Duration, cancellation: &mut watch::Receiver<bool>) -> bool {
    tokio::select! {
        biased;
        _ = cancellation.changed() => true,
        _ = tokio::time::sleep(delay) => *cancellation.borrow(),
    }
}
