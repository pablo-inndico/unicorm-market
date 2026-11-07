//! F2 custody never accepts global-account or position-population requests.
use super::{TopTraderAccountRatioRequest, TopTraderAccountRatioResponse};
use crate::SourceProvenance;

/// Closed pre-I/O refusal; never carries a provider body or secret.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TopTraderAccountCustodyError {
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
pub enum TopTraderAccountRequestAdmission {
    Bound(SourceProvenance),
    Deferred,
}
/// Terminal refusal preserves the original typed response identity.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TopTraderAccountOutputRefusal {
    Full,
    Disconnected,
    AccountingUnavailable,
    ShutdownRetired,
}
/// One terminal notification per bound request; rejection is not invalid-key proof.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TopTraderAccountRequestFailure {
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
pub trait TopTraderAccountRequestCustody: Send + Sync {
    fn try_bind(
        &self,
        request: TopTraderAccountRatioRequest,
    ) -> Result<TopTraderAccountRequestAdmission, TopTraderAccountCustodyError>;
    fn output_refused(
        &self,
        response: TopTraderAccountRatioResponse,
        reason: TopTraderAccountOutputRefusal,
    );
    fn request_failed(
        &self,
        request: TopTraderAccountRatioRequest,
        reason: TopTraderAccountRequestFailure,
    );
    fn retire(&self);
}
/// Returns the original request from a fact or an explicit empty receipt.
pub fn top_account_response_request(
    response: &TopTraderAccountRatioResponse,
) -> TopTraderAccountRatioRequest {
    match response {
        TopTraderAccountRatioResponse::Reported(v) => v.request,
        TopTraderAccountRatioResponse::NotReported { request, .. } => *request,
    }
}
