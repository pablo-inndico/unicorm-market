//! Bounded, interruptible REST exchange behind the existing bootstrap API.
use super::{
    contract::{RpiDepthError, RpiDepthErrorCode},
    io_cancel::until_cancelled,
};
use reqwest::{Client, Url};
use std::sync::atomic::AtomicBool;

pub(super) async fn get(
    client: &Client,
    url: Url,
    maximum: usize,
    cancelled: &AtomicBool,
) -> Result<Vec<u8>, RpiDepthError> {
    tokio::select! {
        biased;
        _ = until_cancelled(cancelled) => Err(RpiDepthError::new(RpiDepthErrorCode::Cancelled, "RPI REST cancelled")),
        result = request(client, url, maximum) => result,
    }
}

async fn request(client: &Client, url: Url, maximum: usize) -> Result<Vec<u8>, RpiDepthError> {
    let mut response = client.get(url).send().await.map_err(transport)?;
    if response.status().is_redirection() {
        return Err(RpiDepthError::new(
            RpiDepthErrorCode::Transport,
            "RPI REST redirect rejected",
        ));
    }
    if !response.status().is_success() {
        return Err(RpiDepthError::new(
            RpiDepthErrorCode::Transport,
            format!("RPI REST status rejected: {}", response.status()),
        ));
    }
    if response
        .content_length()
        .is_some_and(|length| length > maximum as u64)
    {
        return Err(oversized());
    }
    let mut body = Vec::with_capacity(maximum.min(64 * 1024));
    while let Some(chunk) = response.chunk().await.map_err(transport)? {
        if chunk.len() > maximum.saturating_sub(body.len()) {
            return Err(oversized());
        }
        body.extend_from_slice(&chunk);
    }
    Ok(body)
}

fn oversized() -> RpiDepthError {
    RpiDepthError::new(
        RpiDepthErrorCode::OversizedPayload,
        "RPI REST body exceeds byte bound",
    )
}

fn transport(error: reqwest::Error) -> RpiDepthError {
    let code = if error.is_timeout() {
        RpiDepthErrorCode::Timeout
    } else {
        RpiDepthErrorCode::Transport
    };
    RpiDepthError::new(code, format!("RPI REST request failed: {error:#}"))
}
