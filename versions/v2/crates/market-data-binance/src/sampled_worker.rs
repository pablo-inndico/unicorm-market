//! Bounded adapter-private worker shell for low-cadence sampled endpoints.

mod admission;
mod authenticated;
pub(crate) use authenticated::AuthenticatedSampledRoute;
mod credential;
pub use credential::{Credential, CredentialError};
mod publication;
mod resolver;
mod status;
mod timing;
mod transport;
pub(crate) use admission::RequestAttempt;
use timing::{wait, wait_retry};

#[cfg(test)]
#[path = "sampled_worker/diagnostic_spec.rs"]
mod diagnostic_spec;

use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
        mpsc::{Receiver, SyncSender, TryRecvError, sync_channel},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};
use tokio::sync::watch;

#[cfg(test)]
pub(crate) use resolver::select_generation_address;
pub(crate) use status::{SampledWorkerPolicy, SampledWorkerStatusSeed, bounded_retry_delay};
pub use status::{SampledWorkerReason, SampledWorkerState, SampledWorkerStatus};
use status::{
    initial_status, mark_unavailable, micros, record_failure, record_request, update_status,
};
#[cfg(test)]
pub(crate) use transport::execute;
pub(crate) use transport::{
    SampledFailure, SampledFailureKind, SampledHttpRequest, SampledHttpResponse,
};

use publication::publish;

pub(crate) const SAMPLE_QUEUE_CAPACITY: usize = 32;
pub(crate) const MAXIMUM_RESPONSE_BYTES: usize = 1_048_576;
pub(crate) const REQUEST_DEADLINE: Duration = Duration::from_secs(2);
pub(crate) const SHUTDOWN_JOIN_BUDGET: Duration = Duration::from_millis(2_500);
pub(crate) const MAXIMUM_BACKOFF: Duration = Duration::from_secs(60);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum SampledOutputRefusal {
    Full,
    Disconnected,
    AccountingUnavailable,
}

pub(crate) trait SampledEndpoint: Send + 'static {
    type Request: Send + 'static;
    type Output: Send + 'static;
    /// External public I/O budget; authenticated routes use their fixed deadline.
    fn public_request_timeout(&self) -> Duration {
        REQUEST_DEADLINE
    }
    /// Default preserves the original account-only authenticated boundary.
    fn authenticated_route(&self) -> AuthenticatedSampledRoute {
        AuthenticatedSampledRoute::Account
    }
    fn authorization(&self) -> Option<credential::Credential> {
        None
    }
    fn credential_rejected(&mut self, _request: &Self::Request, _rotation_generation: u64) {}

    fn request(
        &mut self,
        request_sequence: u64,
    ) -> Result<(Self::Request, SampledHttpRequest), String>;

    fn request_attempt(&mut self, sequence: u64) -> Result<RequestAttempt<Self::Request>, String> {
        self.request(sequence)
            .map(|(typed, request)| RequestAttempt::Ready(typed, request))
    }

    fn output_refused(&mut self, _output: &Self::Output, _reason: SampledOutputRefusal) {}

    fn request_failed(&mut self, _request: &Self::Request, _reason: SampledFailureKind) {}

    fn parse(
        &mut self,
        request: Self::Request,
        response: SampledHttpResponse,
    ) -> Result<Self::Output, String>;
}

pub(crate) struct SampledWorkerHandle<T> {
    receiver: Receiver<T>,
    cancellation: watch::Sender<bool>,
    join: Option<JoinHandle<()>>,
    status: Arc<Mutex<SampledWorkerStatus>>,
    queue_depth: Arc<AtomicUsize>,
}

impl<T> SampledWorkerHandle<T> {
    pub(crate) fn try_recv(&self) -> Result<Option<T>, String> {
        self.try_recv_observed(|| {})
    }

    fn try_recv_observed(&self, after_receive: impl FnOnce()) -> Result<Option<T>, String> {
        let mut status = match self.status.try_lock() {
            Ok(status) => status,
            Err(std::sync::TryLockError::WouldBlock) => return Ok(None),
            Err(_) => return Err("sampled queue accounting unavailable".to_owned()),
        };
        match self.receiver.try_recv() {
            Ok(value) => {
                after_receive();
                let depth = self
                    .queue_depth
                    .load(Ordering::Acquire)
                    .checked_sub(1)
                    .expect("sampled queue accounting underflow");
                self.queue_depth.store(depth, Ordering::Release);
                status.queue_depth = depth;
                Ok(Some(value))
            }
            Err(TryRecvError::Empty) => Ok(None),
            Err(TryRecvError::Disconnected) if status.state == SampledWorkerState::Stopped => {
                Ok(None)
            }
            Err(TryRecvError::Disconnected) => Err("sampled worker disconnected".to_owned()),
        }
    }

    pub(crate) fn status(&self) -> SampledWorkerStatus {
        self.status
            .lock()
            .expect("sampled-worker status lock poisoned")
            .clone()
    }

    pub(crate) fn shutdown(&mut self) -> Result<(), String> {
        let Some(join) = self.join.take() else {
            return Ok(());
        };
        let started = Instant::now();
        let _ = self.cancellation.send(true);
        join.join()
            .map_err(|_| "sampled worker panicked during shutdown".to_owned())?;
        if started.elapsed() > SHUTDOWN_JOIN_BUDGET {
            return Err("sampled worker exceeded shutdown join budget".to_owned());
        }
        Ok(())
    }
}

impl<T> Drop for SampledWorkerHandle<T> {
    fn drop(&mut self) {
        let _ = self.shutdown();
    }
}

pub(crate) fn start_sampled_worker<E: SampledEndpoint>(
    mut endpoint: E,
    policy: SampledWorkerPolicy,
    status_seed: SampledWorkerStatusSeed,
) -> Result<SampledWorkerHandle<E::Output>, String> {
    let (sender, receiver) = sync_channel(SAMPLE_QUEUE_CAPACITY);
    let (cancellation, worker_cancellation) = watch::channel(false);
    let queue_depth = Arc::new(AtomicUsize::new(0));
    let status = Arc::new(Mutex::new(initial_status(policy.family(), status_seed)));
    let worker_status = Arc::clone(&status);
    let worker_depth = Arc::clone(&queue_depth);
    let join = thread::Builder::new()
        .name(format!("v2-sampled-{}", policy.family()))
        .spawn(move || {
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build();
            match runtime {
                Ok(runtime) => runtime.block_on(run(
                    &mut endpoint,
                    &policy,
                    sender,
                    worker_cancellation,
                    worker_status,
                    worker_depth,
                )),
                Err(error) => update_status(&worker_status, |status| {
                    status.state = SampledWorkerState::Unavailable;
                    status.reason = SampledWorkerReason::RuntimeStartFailed;
                    status.unavailable_reason = Some(format!("runtime creation failed: {error}"));
                }),
            }
        })
        .map_err(|error| format!("cannot start sampled worker: {error}"))?;
    Ok(SampledWorkerHandle {
        receiver,
        cancellation,
        join: Some(join),
        status,
        queue_depth,
    })
}

async fn run<E: SampledEndpoint>(
    endpoint: &mut E,
    policy: &SampledWorkerPolicy,
    sender: SyncSender<E::Output>,
    mut cancellation: watch::Receiver<bool>,
    status: Arc<Mutex<SampledWorkerStatus>>,
    queue_depth: Arc<AtomicUsize>,
) {
    let mut request_sequence = 0_u64;
    let mut failures = 0_u32;
    loop {
        if *cancellation.borrow() {
            break;
        }
        let candidate = match request_sequence.checked_add(1) {
            Some(value) => value,
            None => {
                mark_unavailable(
                    &status,
                    SampledWorkerReason::Protocol,
                    "sampled request sequence overflow",
                );
                break;
            }
        };
        let (typed_request, request) =
            match admission::prepare(endpoint, candidate, &mut cancellation).await {
                Ok(Some(request)) => request,
                Ok(None) => break,
                Err(error) => {
                    mark_unavailable(&status, SampledWorkerReason::Protocol, &error);
                    break;
                }
            };
        request_sequence = candidate;
        record_request(&status, &request);
        match authenticated::dispatch(endpoint, request, &mut cancellation).await {
            Ok(response) => match endpoint.parse(typed_request, response) {
                Ok(output) => {
                    failures = 0;
                    let delay = policy.poll_interval();
                    if !publish(&sender, output, &status, &queue_depth, |output, reason| {
                        endpoint.output_refused(output, reason)
                    }) {
                        break;
                    }
                    if wait(delay, &mut cancellation).await {
                        break;
                    }
                }
                Err(error) => {
                    failures = failures.saturating_add(1);
                    mark_unavailable(
                        &status,
                        SampledWorkerReason::Parse,
                        &format!("sample parse failed: {error}"),
                    );
                    if wait_retry(policy, failures, &mut cancellation, &status).await {
                        break;
                    }
                }
            },
            Err(error) if error.failure.kind == SampledFailureKind::Cancelled => {
                error.notify(endpoint, &typed_request);
                break;
            }
            Err(error) => {
                let error = error.notify(endpoint, &typed_request);
                failures = failures.saturating_add(1);
                record_failure(&status, &error);
                let delay = error
                    .retry_after
                    .filter(|delay| !delay.is_zero())
                    .unwrap_or_else(|| bounded_retry_delay(policy.recovery_backoff(), failures));
                update_status(&status, |status| status.backoff_us = micros(delay));
                if wait(delay, &mut cancellation).await {
                    break;
                }
            }
        }
    }
    update_status(&status, |status| {
        status.state = SampledWorkerState::Stopped;
        status.reason = SampledWorkerReason::None;
        status.backoff_us = 0;
        status.unavailable_reason = None;
    });
}

#[cfg(test)]
#[path = "sampled_worker/distribution_capture_spec.rs"]
mod distribution_capture_spec;
