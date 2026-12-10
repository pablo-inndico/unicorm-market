use std::{net::SocketAddr, time::Duration};

use reqwest::{Client, StatusCode, Url, redirect, retry};
use tokio::{sync::watch, time::Instant};

#[cfg(test)]
use super::REQUEST_DEADLINE;
#[cfg(test)]
use super::diagnostic_spec as diag;
use super::{MAXIMUM_BACKOFF, MAXIMUM_RESPONSE_BYTES, resolver};

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct SampledHttpRequest {
    pub url: String,
    pub source_revision: u64,
    pub source_fingerprint: u64,
    pub sampler_generation: u64,
    pub request_sequence: u64,
    pub provider_weight: u32,
}

#[derive(Clone, Eq, PartialEq)]
pub(crate) struct SampledHttpResponse {
    pub body: Vec<u8>,
    pub request_started_us: u64,
    pub received_at_us: u64,
    pub source_revision: u64,
    pub source_fingerprint: u64,
    pub sampler_generation: u64,
    pub request_sequence: u64,
}

impl std::fmt::Debug for SampledHttpResponse {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SampledHttpResponse")
            .field("body_bytes", &self.body.len())
            .field("request_started_us", &self.request_started_us)
            .field("received_at_us", &self.received_at_us)
            .field("source_revision", &self.source_revision)
            .field("source_fingerprint", &self.source_fingerprint)
            .field("sampler_generation", &self.sampler_generation)
            .field("request_sequence", &self.request_sequence)
            .finish()
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum SampledFailureKind {
    Cancelled,
    Timeout,
    Dns,
    Transport,
    Protocol,
    RateLimited,
    Oversized,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct SampledFailure {
    pub kind: SampledFailureKind,
    pub message: String,
    pub retry_after: Option<Duration>,
}

impl SampledFailure {
    pub(crate) fn new(kind: SampledFailureKind, message: impl Into<String>) -> Self {
        Self {
            kind,
            message: message.into(),
            retry_after: None,
        }
    }

    fn rate_limited(retry_after: Option<Duration>) -> Self {
        Self {
            kind: SampledFailureKind::RateLimited,
            message: "sampled endpoint rate limited".to_owned(),
            retry_after,
        }
    }
}

#[cfg(test)]
pub(crate) async fn execute(
    request: SampledHttpRequest,
    cancellation: &mut watch::Receiver<bool>,
) -> Result<SampledHttpResponse, SampledFailure> {
    execute_with_timeout(request, cancellation, REQUEST_DEADLINE).await
}

pub(crate) async fn execute_with_timeout(
    request: SampledHttpRequest,
    cancellation: &mut watch::Receiver<bool>,
    timeout: Duration,
) -> Result<SampledHttpResponse, SampledFailure> {
    if *cancellation.borrow() {
        return Err(cancelled());
    }
    #[cfg(test)]
    diag::begin(&request);
    let request_started_us = now_us()?;
    let deadline = Instant::now() + timeout;
    #[cfg(test)]
    diag::deadline(deadline);
    let operation = request_to_completion(&request, request_started_us);
    tokio::select! {
        biased;
        _ = cancellation.changed() => {
            #[cfg(test)]
            diag::finish(Some(SampledFailureKind::Cancelled));
            Err(cancelled())
        },
        result = tokio::time::timeout_at(deadline, operation) => {
            #[cfg(test)]
            match &result {
                Ok(inner) => diag::finish(inner.as_ref().err().map(|error| error.kind)),
                Err(error) => {
                    diag::note_error(error);
                    diag::finish(Some(SampledFailureKind::Timeout));
                }
            }
            result.map_err(|_| SampledFailure::new(
                SampledFailureKind::Timeout,
                "sampled request absolute deadline expired",
            ))?
        }
    }
}

async fn request_to_completion(
    request: &SampledHttpRequest,
    request_started_us: u64,
) -> Result<SampledHttpResponse, SampledFailure> {
    let url = Url::parse(&request.url).map_err(|error| {
        SampledFailure::new(
            SampledFailureKind::Protocol,
            format!("invalid sampled endpoint URL: {error}"),
        )
    })?;
    let host = url.host_str().ok_or_else(|| {
        SampledFailure::new(SampledFailureKind::Protocol, "sampled endpoint has no host")
    })?;
    let port = url.port_or_known_default().ok_or_else(|| {
        SampledFailure::new(SampledFailureKind::Protocol, "sampled endpoint has no port")
    })?;
    let address = resolver::resolve_one(host, port, request.request_sequence).await?;
    #[cfg(test)]
    diag::note(diag::Phase::ClientBegin);
    let client = pinned_client(host, address)?;
    #[cfg(test)]
    diag::note(diag::Phase::ClientEnd);
    #[cfg(test)]
    diag::note(diag::Phase::SendBegin);
    let mut response = client.get(url).send().await.map_err(|error| {
        #[cfg(test)]
        diag::note_error(&error);
        transport(format!("sampled request failed: {error}"))
    })?;
    let status = response.status();
    #[cfg(test)]
    diag::headers(status.as_u16());
    if status == StatusCode::TOO_MANY_REQUESTS {
        return Err(SampledFailure::rate_limited(retry_after(&response)));
    }
    if status.is_redirection() {
        return Err(transport("sampled endpoint redirect rejected"));
    }
    if !status.is_success() {
        return Err(SampledFailure::new(
            SampledFailureKind::Protocol,
            format!("sampled endpoint status rejected: {status}"),
        ));
    }
    if response
        .content_length()
        .is_some_and(|length| length > MAXIMUM_RESPONSE_BYTES as u64)
    {
        return Err(oversized());
    }
    let mut body = Vec::with_capacity(16 * 1024);
    while let Some(chunk) = response.chunk().await.map_err(|error| {
        #[cfg(test)]
        diag::note_error(&error);
        transport(format!("sampled response body failed: {error}"))
    })? {
        if body.len().saturating_add(chunk.len()) > MAXIMUM_RESPONSE_BYTES {
            return Err(oversized());
        }
        body.extend_from_slice(&chunk);
    }
    Ok(SampledHttpResponse {
        body,
        request_started_us,
        received_at_us: now_us()?,
        source_revision: request.source_revision,
        source_fingerprint: request.source_fingerprint,
        sampler_generation: request.sampler_generation,
        request_sequence: request.request_sequence,
    })
}

pub(super) fn pinned_client(host: &str, address: SocketAddr) -> Result<Client, SampledFailure> {
    Client::builder()
        .retry(retry::never())
        .no_proxy()
        .redirect(redirect::Policy::none())
        .resolve(host, address)
        .build()
        .map_err(|error| {
            #[cfg(test)]
            diag::returned_error(diag::Phase::ClientEnd, &error);
            transport(format!("sampled client creation failed: {error}"))
        })
}

pub(super) fn retry_after(response: &reqwest::Response) -> Option<Duration> {
    let seconds = response
        .headers()
        .get(reqwest::header::RETRY_AFTER)?
        .to_str()
        .ok()?
        .trim()
        .parse::<u64>()
        .ok()?;
    Some(Duration::from_secs(seconds).min(MAXIMUM_BACKOFF))
}

pub(super) fn now_us() -> Result<u64, SampledFailure> {
    let elapsed = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|_| transport("system clock precedes Unix epoch"))?;
    u64::try_from(elapsed.as_micros()).map_err(|_| transport("system time exceeds u64 micros"))
}

fn cancelled() -> SampledFailure {
    SampledFailure::new(SampledFailureKind::Cancelled, "sampled request cancelled")
}

fn transport(message: impl Into<String>) -> SampledFailure {
    SampledFailure::new(SampledFailureKind::Transport, message)
}

fn oversized() -> SampledFailure {
    SampledFailure::new(
        SampledFailureKind::Oversized,
        "sampled response exceeds one-MiB bound",
    )
}
