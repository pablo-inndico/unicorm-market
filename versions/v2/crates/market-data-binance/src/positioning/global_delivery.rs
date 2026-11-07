//! External request-custody port; full internal Settings never cross it.
use super::{GlobalAccountRatioRequest, GlobalAccountRatioResponse};
use crate::SourceProvenance;

/// Closed request admission failures, with no provider body or secret.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum GlobalAccountCustodyError {
    Unavailable,
    InvalidIdentity,
    InvalidSequence,
    UnsupportedPolicy,
    Capacity,
    Budget,
    RestartRequired,
    Retired,
}

/// Pre-I/O admission; a deferred attempt owns no slot and consumes no ordinal.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum GlobalAccountRequestAdmission {
    Bound(SourceProvenance),
    Deferred,
}

/// A parsed response was refused before ordinary delivery.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum GlobalAccountOutputRefusal {
    Full,
    Disconnected,
    AccountingUnavailable,
    ShutdownRetired,
}

/// Terminal request failure; clocks not exposed by transport stay unavailable.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum GlobalAccountRequestFailure {
    Cancelled,
    Timeout,
    Dns,
    Transport,
    Protocol,
    RateLimited,
    Oversized,
    Parse,
}

/// One authority binds each actual request BEFORE external I/O.
/// The template's seed RF/FP are replaced by the returned coherent provenance.
/// Callbacks must be bounded and nonblocking; refusal retains original clocks.
/// retire is terminal/idempotent and covers otherwise unresolved bindings.
pub trait GlobalAccountRequestCustody: Send + Sync {
    fn bind(
        &self,
        request: GlobalAccountRatioRequest,
    ) -> Result<SourceProvenance, GlobalAccountCustodyError>;
    /// Compatible default: legacy errors remain errors, never implicit deferrals.
    /// An override may defer only healthy pre-binding contention, without I/O.
    fn try_bind(
        &self,
        request: GlobalAccountRatioRequest,
    ) -> Result<GlobalAccountRequestAdmission, GlobalAccountCustodyError> {
        self.bind(request).map(GlobalAccountRequestAdmission::Bound)
    }
    fn output_refused(
        &self,
        response: GlobalAccountRatioResponse,
        reason: GlobalAccountOutputRefusal,
    );
    fn request_failed(
        &self,
        request: GlobalAccountRatioRequest,
        reason: GlobalAccountRequestFailure,
    );
    fn retire(&self);
}

/// Extracts the complete request identity from either a fact or an empty receipt.
pub fn global_response_request(response: &GlobalAccountRatioResponse) -> GlobalAccountRatioRequest {
    match response {
        GlobalAccountRatioResponse::Reported(v) => v.request,
        GlobalAccountRatioResponse::NotReported { request, .. } => *request,
    }
}
