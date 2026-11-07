use std::{
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};

pub(crate) use super::envelope::BatchLossEnvelope;
#[cfg(test)]
pub(crate) use super::envelope::batch_loss_envelope_for_test;
#[cfg(test)]
pub(crate) use super::projection::HistoricalRequestProjection;
pub(crate) use super::projection::HistoricalRequestProjectionAuthority;

use crate::sampled_worker::{
    SampledEndpoint, SampledHttpRequest, SampledHttpResponse, SampledWorkerHandle,
    SampledWorkerPolicy, SampledWorkerStatus, SampledWorkerStatusSeed, start_sampled_worker,
};

use super::{
    HistoricalOpenInterestBatch, HistoricalOpenInterestRequest,
    parse_historical_open_interest_response,
};

/// Complete external projection for the credential-free historical OI sampler.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct HistoricalOpenInterestSamplerConfig {
    pub endpoint: String,
    pub request: HistoricalOpenInterestRequest,
    pub poll_interval: Duration,
    pub recovery_backoff: Duration,
}

impl HistoricalOpenInterestSamplerConfig {
    #[must_use]
    pub fn binance_usdm(
        request: HistoricalOpenInterestRequest,
        poll_interval: Duration,
        recovery_backoff: Duration,
    ) -> Self {
        let symbol = &request.symbol;
        let period = &request.period;
        let limit = request.limit;
        Self {
            endpoint: format!(
                "https://fapi.binance.com/futures/data/openInterestHist?symbol={symbol}&period={period}&limit={limit}"
            ),
            request,
            poll_interval,
            recovery_backoff,
        }
    }

    fn validate(&self) -> Result<(), String> {
        if self.endpoint.trim().is_empty()
            || self.request.symbol.trim().is_empty()
            || self.request.period != "5m"
            || self.request.limit == 0
            || self.request.limit > 30
            || self.request.sampler_generation == 0
            || self.poll_interval.is_zero()
            || self.recovery_backoff.is_zero()
        {
            return Err("invalid historical OI sampler configuration".to_owned());
        }
        Ok(())
    }
}

/// Worker status with both frozen batch drops and exact Slice-D row drops.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct HistoricalOpenInterestStatus {
    pub worker: SampledWorkerStatus,
    pub dropped_rows: u64,
    pub queue_capacity: usize,
}

/// Non-blocking handle for the independent historical OI worker.
pub struct HistoricalOpenInterestSampler {
    inner: SampledWorkerHandle<BatchLossEnvelope>,
    request_projection: HistoricalRequestProjectionAuthority,
    dropped_rows: Arc<AtomicU64>,
    terminal: Option<(HistoricalOpenInterestStatus, Result<(), String>)>,
}

impl HistoricalOpenInterestSampler {
    pub fn start(config: HistoricalOpenInterestSamplerConfig) -> Result<Self, String> {
        let request_projection = HistoricalRequestProjectionAuthority::new(
            config.request.source_revision,
            config.request.source_fingerprint,
            config.request.future_tolerance_us,
        );
        config.validate()?;
        let dropped_rows = Arc::new(AtomicU64::new(0));
        let policy = SampledWorkerPolicy::new(
            "historical-open-interest",
            config.poll_interval,
            config.recovery_backoff,
        )?;
        let endpoint = HistoricalOpenInterestEndpoint {
            url: config.endpoint,
            request: config.request,
            request_projection: request_projection.clone(),
            dropped_rows: Arc::clone(&dropped_rows),
        };
        let seed = SampledWorkerStatusSeed {
            source_revision: endpoint.request.source_revision,
            source_fingerprint: endpoint.request.source_fingerprint,
            sampler_generation: endpoint.request.sampler_generation,
            request_sequence: endpoint.request.request_sequence,
        };
        Ok(Self {
            inner: start_sampled_worker(endpoint, policy, seed)?,
            request_projection,
            dropped_rows,
            terminal: None,
        })
    }

    /// Receives and disarms one batch without waiting for network work.
    pub fn poll(&self) -> Result<Option<HistoricalOpenInterestBatch>, String> {
        self.inner
            .try_recv()
            .map(|value| value.map(BatchLossEnvelope::into_batch))
    }

    #[must_use]
    pub fn status(&self) -> HistoricalOpenInterestStatus {
        HistoricalOpenInterestStatus {
            worker: self.inner.status(),
            dropped_rows: self.dropped_rows.load(Ordering::Acquire),
            queue_capacity: crate::sampled_worker::SAMPLE_QUEUE_CAPACITY,
        }
    }

    pub fn update_request_projection(
        &self,
        source_revision: u64,
        source_fingerprint: u64,
        future_tolerance_us: u64,
    ) -> Result<(), String> {
        self.request_projection
            .update(source_revision, source_fingerprint, future_tolerance_us)
    }

    /// Finalizes this source and retains its first terminal status and outcome.
    /// Unlike shutdown, finish explicitly accounts for all undelivered rows.
    pub fn finish(&mut self) -> (HistoricalOpenInterestStatus, Result<(), String>) {
        if let Some(terminal) = &self.terminal {
            return terminal.clone();
        }
        let result = self.inner.shutdown();
        self.complete_finish(result)
    }

    fn complete_finish(
        &mut self,
        result: Result<(), String>,
    ) -> (HistoricalOpenInterestStatus, Result<(), String>) {
        // The worker is joined even when it reports a shutdown error. Each
        // queued envelope stays armed until explicitly dropped here.
        for _ in 0..crate::sampled_worker::SAMPLE_QUEUE_CAPACITY {
            match self.inner.try_recv() {
                Ok(Some(envelope)) => drop(envelope),
                Ok(None) | Err(_) => break,
            }
        }
        let terminal = (self.status(), result);
        self.terminal = Some(terminal.clone());
        terminal
    }

    pub fn shutdown(&mut self) -> Result<(), String> {
        self.inner.shutdown()
    }
}

struct HistoricalOpenInterestEndpoint {
    url: String,
    request: HistoricalOpenInterestRequest,
    request_projection: HistoricalRequestProjectionAuthority,
    dropped_rows: Arc<AtomicU64>,
}

impl SampledEndpoint for HistoricalOpenInterestEndpoint {
    type Request = HistoricalOpenInterestRequest;
    type Output = BatchLossEnvelope;

    fn request(
        &mut self,
        request_sequence: u64,
    ) -> Result<(Self::Request, SampledHttpRequest), String> {
        let projection = self.request_projection.load()?;
        let mut typed = self.request.clone();
        typed.request_sequence = request_sequence;
        typed.source_revision = projection.source_revision;
        typed.source_fingerprint = projection.source_fingerprint;
        typed.future_tolerance_us = projection.future_tolerance_us;
        let generation = typed.sampler_generation;
        Ok((
            typed,
            SampledHttpRequest {
                url: self.url.clone(),
                source_revision: projection.source_revision,
                source_fingerprint: projection.source_fingerprint,
                sampler_generation: generation,
                request_sequence,
                provider_weight: 0,
            },
        ))
    }

    fn parse(
        &mut self,
        request: Self::Request,
        response: SampledHttpResponse,
    ) -> Result<Self::Output, String> {
        if response.source_revision != request.source_revision
            || response.source_fingerprint != request.source_fingerprint
            || response.sampler_generation != request.sampler_generation
            || response.request_sequence != request.request_sequence
        {
            return Err("historical OI response provenance mismatch".to_owned());
        }
        let body = std::str::from_utf8(&response.body)
            .map_err(|error| format!("historical OI response is not UTF-8: {error}"))?;
        let batch = parse_historical_open_interest_response(
            body,
            &request,
            response.request_started_us,
            response.received_at_us,
        )?;
        Ok(BatchLossEnvelope::new(
            batch,
            Arc::clone(&self.dropped_rows),
        ))
    }
}

#[cfg(test)]
mod terminal_spec {
    #[test]
    fn first_shutdown_failure_is_preserved_with_final_row_counts() {
        let mut fixture = super::super::queue_spec::Fixture::new(7, 1);
        fixture.wait_for(|status| status.worker.queue_depth == 1);
        fixture.sampler.inner.shutdown().unwrap();
        // Inject a shutdown result after an actual join; no native fault claim.
        let first = fixture
            .sampler
            .complete_finish(Err("controlled shutdown error".into()));
        let repeated = fixture.sampler.finish();
        assert_eq!(first, repeated);
        assert_eq!(first.0.dropped_rows, 7);
        assert_eq!(first.0.worker.queue_depth, 0);
        assert_eq!(first.1, Err("controlled shutdown error".to_owned()));
    }
}
