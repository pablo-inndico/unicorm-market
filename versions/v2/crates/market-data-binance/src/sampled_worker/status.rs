use std::{sync::Mutex, time::Duration};

use crate::SourceProvenance;

use super::{
    MAXIMUM_BACKOFF,
    transport::{SampledFailure, SampledFailureKind, SampledHttpRequest},
};

#[derive(Clone, Debug)]
pub(crate) struct SampledWorkerPolicy {
    family: &'static str,
    poll_interval: Duration,
    recovery_backoff: Duration,
}

impl SampledWorkerPolicy {
    pub(crate) fn new(
        family: &'static str,
        poll_interval: Duration,
        recovery_backoff: Duration,
    ) -> Result<Self, String> {
        if family.trim().is_empty() || poll_interval.is_zero() || recovery_backoff.is_zero() {
            return Err("invalid sampled-worker policy".to_owned());
        }
        Ok(Self {
            family,
            poll_interval,
            recovery_backoff,
        })
    }

    pub(crate) fn family(&self) -> &'static str {
        self.family
    }

    pub(crate) fn poll_interval(&self) -> Duration {
        self.poll_interval
    }

    pub(crate) fn recovery_backoff(&self) -> Duration {
        self.recovery_backoff
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SampledWorkerState {
    Starting,
    Healthy,
    Unavailable,
    RateLimited,
    Saturated,
    Stopped,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SampledWorkerReason {
    None,
    RuntimeStartFailed,
    Dns,
    Timeout,
    Transport,
    Protocol,
    RateLimited,
    ResponseOversized,
    Parse,
    OutputSaturated,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SampledWorkerStatus {
    pub family: &'static str,
    pub state: SampledWorkerState,
    pub reason: SampledWorkerReason,
    pub source_revision: u64,
    pub source_fingerprint: u64,
    pub sampler_generation: u64,
    pub request_sequence: u64,
    pub requests: u64,
    pub provider_weight: u64,
    pub rate_limits: u64,
    pub queue_depth: usize,
    pub queue_high_water: usize,
    pub dropped_outputs: u64,
    pub backoff_us: u64,
    pub unavailable_reason: Option<String>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct SampledWorkerStatusSeed {
    pub(crate) source_revision: u64,
    pub(crate) source_fingerprint: u64,
    pub(crate) sampler_generation: u64,
    pub(crate) request_sequence: u64,
}

impl SampledWorkerStatusSeed {
    pub(crate) const fn new(
        source_revision: u64,
        source_fingerprint: u64,
        sampler_generation: u64,
    ) -> Self {
        Self {
            source_revision,
            source_fingerprint,
            sampler_generation,
            request_sequence: 0,
        }
    }

    pub(crate) const fn from_provenance(
        provenance: SourceProvenance,
        sampler_generation: u64,
    ) -> Self {
        Self::new(
            provenance.source_revision,
            provenance.source_fingerprint,
            sampler_generation,
        )
    }
}

pub(super) fn initial_status(
    family: &'static str,
    seed: SampledWorkerStatusSeed,
) -> SampledWorkerStatus {
    SampledWorkerStatus {
        family,
        state: SampledWorkerState::Starting,
        reason: SampledWorkerReason::None,
        source_revision: seed.source_revision,
        source_fingerprint: seed.source_fingerprint,
        sampler_generation: seed.sampler_generation,
        request_sequence: seed.request_sequence,
        requests: 0,
        provider_weight: 0,
        rate_limits: 0,
        queue_depth: 0,
        queue_high_water: 0,
        dropped_outputs: 0,
        backoff_us: 0,
        unavailable_reason: None,
    }
}

pub(super) fn record_request(status: &Mutex<SampledWorkerStatus>, request: &SampledHttpRequest) {
    update_status(status, |status| {
        status.source_revision = request.source_revision;
        status.source_fingerprint = request.source_fingerprint;
        status.sampler_generation = request.sampler_generation;
        status.request_sequence = request.request_sequence;
        status.requests = status.requests.saturating_add(1);
        status.provider_weight = status
            .provider_weight
            .saturating_add(u64::from(request.provider_weight));
    });
}

pub(super) fn record_failure(status: &Mutex<SampledWorkerStatus>, error: &SampledFailure) {
    update_status(status, |status| {
        status.state = if error.kind == SampledFailureKind::RateLimited {
            status.rate_limits = status.rate_limits.saturating_add(1);
            SampledWorkerState::RateLimited
        } else {
            SampledWorkerState::Unavailable
        };
        status.reason = match error.kind {
            SampledFailureKind::Cancelled => SampledWorkerReason::None,
            SampledFailureKind::Timeout => SampledWorkerReason::Timeout,
            SampledFailureKind::Dns => SampledWorkerReason::Dns,
            SampledFailureKind::Transport => SampledWorkerReason::Transport,
            SampledFailureKind::Protocol => SampledWorkerReason::Protocol,
            SampledFailureKind::RateLimited => SampledWorkerReason::RateLimited,
            SampledFailureKind::Oversized => SampledWorkerReason::ResponseOversized,
        };
        status.unavailable_reason = Some(error.message.clone());
    });
}

pub(super) fn mark_unavailable(
    status: &Mutex<SampledWorkerStatus>,
    reason: SampledWorkerReason,
    detail: &str,
) {
    update_status(status, |status| {
        status.state = SampledWorkerState::Unavailable;
        status.reason = reason;
        status.unavailable_reason = Some(detail.to_owned());
    });
}

pub(super) fn update_status(
    status: &Mutex<SampledWorkerStatus>,
    update: impl FnOnce(&mut SampledWorkerStatus),
) {
    if let Ok(mut status) = status.lock() {
        update(&mut status);
    }
}

pub(super) fn micros(duration: Duration) -> u64 {
    u64::try_from(duration.as_micros()).unwrap_or(u64::MAX)
}

pub(crate) fn bounded_retry_delay(base: Duration, attempt: u32) -> Duration {
    let exponent = attempt.saturating_sub(1).min(31);
    base.saturating_mul(1_u32 << exponent).min(MAXIMUM_BACKOFF)
}

#[cfg(test)]
mod tests {
    use super::{SampledWorkerStatusSeed, initial_status};

    #[test]
    fn initial_status_carries_settings_identity_before_the_first_request() {
        let status = initial_status("funding-policy", SampledWorkerStatusSeed::new(17, 19, 3));

        assert_eq!(status.source_revision, 17);
        assert_eq!(status.source_fingerprint, 19);
        assert_eq!(status.sampler_generation, 3);
        assert_eq!(status.request_sequence, 0);
        assert_eq!(status.requests, 0);
    }
}
