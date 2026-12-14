//! F3 custody never accepts global-account or top-trader-account requests.
use super::{TopTraderPositionRatioRequest, TopTraderPositionRatioResponse};
use crate::SourceProvenance;

/// Closed pre-I/O refusal; never carries a provider body or secret.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TopTraderPositionCustodyError {
    Unavailable,
    InvalidIdentity,
    InvalidSequence,
    Capacity,
    Budget,
    RestartRequired,
    Retired,
}
/// Deferred admission owns no binding or request ordinal.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TopTraderPositionRequestAdmission {
    Bound(SourceProvenance),
    Deferred,
}
/// Terminal refusal preserves the original typed response identity.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TopTraderPositionOutputRefusal {
    Full,
    Disconnected,
    AccountingUnavailable,
    ShutdownRetired,
}
/// One terminal notification per bound request; rejection is not invalid-key proof.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TopTraderPositionRequestFailure {
    Cancelled,
    Timeout,
    Dns,
    Transport,
    Protocol,
    RateLimited,
    Oversized,
    Parse,
    AccessRejected { rotation_generation: u64 },
}
/// Nonblocking original-request authority at the external Binance boundary.
/// Internal implementations retain the complete immutable Settings Arc.
/// A Deferred result has no side effect. retire is terminal and idempotent.
pub trait TopTraderPositionRequestCustody: Send + Sync {
    fn try_bind(
        &self,
        request: TopTraderPositionRatioRequest,
    ) -> Result<TopTraderPositionRequestAdmission, TopTraderPositionCustodyError>;
    fn output_refused(
        &self,
        response: TopTraderPositionRatioResponse,
        reason: TopTraderPositionOutputRefusal,
    );
    fn request_failed(
        &self,
        request: TopTraderPositionRatioRequest,
        reason: TopTraderPositionRequestFailure,
    );
    fn retire(&self);
}
/// Returns the original request from a fact or an explicit empty receipt.
pub fn top_position_response_request(
    response: &TopTraderPositionRatioResponse,
) -> TopTraderPositionRatioRequest {
    match response {
        TopTraderPositionRatioResponse::Reported(v) => v.request,
        TopTraderPositionRatioResponse::NotReported { request, .. } => *request,
    }
}
