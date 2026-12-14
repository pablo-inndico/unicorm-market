//! Credential-local executor; public endpoints retain the original None path.
use super::{
    MAXIMUM_RESPONSE_BYTES, REQUEST_DEADLINE, SampledEndpoint,
    credential::Credential,
    transport::{
        self, SampledFailure, SampledFailureKind as K, SampledHttpRequest, SampledHttpResponse,
    },
};
use reqwest::{StatusCode, Url};
use tokio::{sync::watch, time::Instant};

/// Closed request population selected by its endpoint, never by a URL alone.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum AuthenticatedSampledRoute {
    Account,
    Position,
}

#[derive(Debug)]
pub(super) enum Notification {
    General,
    AccessRejected { rotation_generation: u64 },
}
#[derive(Debug)]
pub(super) struct DispatchedFailure {
    pub(super) failure: SampledFailure,
    notification: Notification,
}
impl DispatchedFailure {
    /// Exactly one terminal callback, against the original request/key generation.
    pub(super) fn notify<E: SampledEndpoint>(
        self,
        endpoint: &mut E,
        request: &E::Request,
    ) -> SampledFailure {
        match self.notification {
            Notification::General => endpoint.request_failed(request, self.failure.kind),
            Notification::AccessRejected {
                rotation_generation,
            } => endpoint.credential_rejected(request, rotation_generation),
        }
        self.failure
    }
}
pub(super) async fn dispatch<E: SampledEndpoint>(
    endpoint: &E,
    request: SampledHttpRequest,
    cancellation: &mut watch::Receiver<bool>,
) -> Result<SampledHttpResponse, DispatchedFailure> {
    match endpoint.authorization() {
        None => transport::execute_with_timeout(
            request,
            cancellation,
            endpoint.public_request_timeout(),
        )
        .await
        .map_err(|failure| DispatchedFailure {
            failure,
            notification: Notification::General,
        }),
        Some(credential) => match endpoint.authenticated_route() {
            AuthenticatedSampledRoute::Account => execute(request, credential, cancellation).await,
            AuthenticatedSampledRoute::Position => {
                execute_for_route(
                    request,
                    credential,
                    cancellation,
                    AuthenticatedSampledRoute::Position,
                )
                .await
            }
        },
    }
}
fn refused(kind: K) -> DispatchedFailure {
    let message = match kind {
        K::Cancelled => "authenticated sampled request cancelled",
        K::Timeout => "authenticated sampled request absolute deadline expired",
        K::Dns => "authenticated sampled DNS failed",
        K::Transport => "authenticated sampled transport failed",
        K::Protocol => "authenticated sampled request or response refused",
        K::RateLimited => "authenticated sampled endpoint rate limited",
        K::Oversized => "authenticated sampled response exceeds one-MiB limit",
    };
    DispatchedFailure {
        failure: SampledFailure::new(kind, message),
        notification: Notification::General,
    }
}
pub(super) async fn execute(
    request: SampledHttpRequest,
    credential: Credential,
    cancellation: &mut watch::Receiver<bool>,
) -> Result<SampledHttpResponse, DispatchedFailure> {
    execute_for_route(
        request,
        credential,
        cancellation,
        AuthenticatedSampledRoute::Account,
    )
    .await
}
async fn execute_for_route(
    request: SampledHttpRequest,
    credential: Credential,
    cancellation: &mut watch::Receiver<bool>,
    route: AuthenticatedSampledRoute,
) -> Result<SampledHttpResponse, DispatchedFailure> {
    if *cancellation.borrow() {
        return Err(refused(K::Cancelled));
    }
    let started = transport::now_us().map_err(|e| refused(e.kind))?;
    let deadline = Instant::now() + REQUEST_DEADLINE;
    tokio::select! {
        biased;
        _ = cancellation.changed() => Err(refused(K::Cancelled)),
        result = tokio::time::timeout_at(deadline, complete(&request, &credential, started, route)) => {
            let result = result.map_err(|_| refused(K::Timeout))?;
            if Instant::now() >= deadline { Err(refused(K::Timeout)) } else { result }
        }
    }
}
async fn complete(
    request: &SampledHttpRequest,
    credential: &Credential,
    started: u64,
    route: AuthenticatedSampledRoute,
) -> Result<SampledHttpResponse, DispatchedFailure> {
    if request.url.len() > 2048 {
        return Err(refused(K::Protocol));
    }
    let url = Url::parse(&request.url).map_err(|_| refused(K::Protocol))?;
    let allowed = match route {
        AuthenticatedSampledRoute::Account => target_allowed(&url, credential),
        AuthenticatedSampledRoute::Position => target_allowed_for(&url, credential, route),
    };
    if !allowed {
        return Err(refused(K::Protocol));
    }
    let host = url.host_str().ok_or_else(|| refused(K::Protocol))?;
    let port = url
        .port_or_known_default()
        .ok_or_else(|| refused(K::Protocol))?;
    let address = super::resolver::resolve_one(host, port, request.request_sequence)
        .await
        .map_err(|e| refused(e.kind))?;
    let client = transport::pinned_client(host, address).map_err(|e| refused(e.kind))?;
    let mut response = credential
        .apply(client.get(url))
        .send()
        .await
        .map_err(|_| refused(K::Transport))?;
    let status = response.status();
    if matches!(status, StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN) {
        return Err(DispatchedFailure {
            failure: SampledFailure::new(K::Protocol, "sampled market-data access rejected"),
            notification: Notification::AccessRejected {
                rotation_generation: credential.rotation_generation(),
            },
        });
    }
    if status == StatusCode::TOO_MANY_REQUESTS {
        let mut error = refused(K::RateLimited);
        error.failure.retry_after = transport::retry_after(&response);
        return Err(error);
    }
    if status.is_redirection() {
        return Err(refused(K::Transport));
    }
    if status != StatusCode::OK {
        return Err(refused(K::Protocol));
    }
    if response
        .content_length()
        .is_some_and(|n| n > MAXIMUM_RESPONSE_BYTES as u64)
    {
        return Err(refused(K::Oversized));
    }
    let mut body = Vec::with_capacity(16 * 1024);
    while let Some(chunk) = response.chunk().await.map_err(|_| refused(K::Transport))? {
        if body.len().saturating_add(chunk.len()) > MAXIMUM_RESPONSE_BYTES {
            return Err(refused(K::Oversized));
        }
        body.extend_from_slice(&chunk);
    }
    let received = transport::now_us().map_err(|e| refused(e.kind))?;
    let text = std::str::from_utf8(&body).map_err(|_| refused(K::Protocol))?;
    if credential.contains_secret(text) {
        return Err(refused(K::Protocol));
    }
    Ok(SampledHttpResponse {
        body,
        request_started_us: started,
        received_at_us: received,
        source_revision: request.source_revision,
        source_fingerprint: request.source_fingerprint,
        sampler_generation: request.sampler_generation,
        request_sequence: request.request_sequence,
    })
}
pub(super) fn target_allowed(url: &Url, credential: &Credential) -> bool {
    target_allowed_for(url, credential, AuthenticatedSampledRoute::Account)
}

#[cfg(test)]
#[path = "auth_spec.rs"]
mod spec;

pub(super) fn target_allowed_for(
    url: &Url,
    credential: &Credential,
    route: AuthenticatedSampledRoute,
) -> bool {
    let allowed_path = match route {
        AuthenticatedSampledRoute::Account => crate::positioning::TOP_TRADER_ACCOUNT_ROUTE,
        AuthenticatedSampledRoute::Position => crate::positioning::TOP_TRADER_POSITION_ROUTE,
    };
    if url.as_str().len() > 2048
        || !url.username().is_empty()
        || url.password().is_some()
        || url.fragment().is_some()
        || url.path() != allowed_path
        || credential.contains_secret(url.as_str())
    {
        return false;
    }
    let (mut symbol, mut period, mut limit) = (None, None, None);
    for (key, value) in url.query_pairs() {
        if credential.contains_secret(&value) {
            return false;
        }
        match key.as_ref() {
            "symbol" if symbol.is_none() => symbol = Some(value),
            "period" if period.is_none() => period = Some(value),
            "limit" if limit.is_none() => limit = Some(value),
            _ => return false,
        }
    }
    if symbol.is_none_or(|s| crate::AdapterPairIdentity::new(&s).is_err())
        || period.as_deref() != Some("5m")
        || limit.as_deref() != Some("1")
    {
        return false;
    }
    #[cfg(test)]
    if let Some(destination) = credential.test_destination() {
        return url.scheme() == "http"
            && url.port() == Some(destination.port())
            && url
                .host_str()
                .and_then(|s| s.parse::<std::net::IpAddr>().ok())
                == Some(destination.ip());
    }
    url.scheme() == "https"
        && url.host_str() == Some("fapi.binance.com")
        && url.port_or_known_default() == Some(443)
}
#[cfg(test)]
#[path = "positioning_routes_spec.rs"]
mod positioning_routes_spec;
