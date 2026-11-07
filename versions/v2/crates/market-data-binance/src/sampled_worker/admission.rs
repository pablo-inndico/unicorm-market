//! Optional pre-I/O deferral. This budget is separate from the HTTP deadline.
use super::{SampledEndpoint, SampledHttpRequest, wait};
use std::time::Duration;
use tokio::sync::watch;
pub(crate) const ADMISSION_BUDGET: Duration = Duration::from_secs(2);
const RETRY_DELAY: Duration = Duration::from_millis(2);
pub(crate) enum RequestAttempt<T> {
    Ready(T, SampledHttpRequest),
    Deferred,
}
pub(super) async fn prepare<E: SampledEndpoint>(
    endpoint: &mut E,
    candidate: u64,
    cancellation: &mut watch::Receiver<bool>,
) -> Result<Option<(E::Request, SampledHttpRequest)>, String> {
    if *cancellation.borrow() {
        return Ok(None);
    }
    match endpoint.request_attempt(candidate)? {
        RequestAttempt::Ready(typed, request) => return Ok(Some((typed, request))),
        RequestAttempt::Deferred => {}
    }
    // Default endpoints return above, without installing an admission timer.
    let deadline = tokio::time::Instant::now() + ADMISSION_BUDGET;
    loop {
        if *cancellation.borrow() {
            return Ok(None);
        }
        let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
        if remaining.is_zero() {
            return Err("sampled-request admission budget exhausted".into());
        }
        if wait(RETRY_DELAY.min(remaining), cancellation).await {
            return Ok(None);
        }
        if tokio::time::Instant::now() >= deadline {
            return Err("sampled-request admission budget exhausted".into());
        }
        match endpoint.request_attempt(candidate)? {
            RequestAttempt::Ready(typed, request) => return Ok(Some((typed, request))),
            RequestAttempt::Deferred => {}
        }
    }
}
#[cfg(test)]
#[path = "admission_spec.rs"]
mod spec;
