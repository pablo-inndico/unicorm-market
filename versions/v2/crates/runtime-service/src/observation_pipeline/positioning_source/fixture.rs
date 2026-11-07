use super::*;
use v2_runtime_core::{SettingsCandidate, SettingsPort};
pub(super) fn settings() -> (SettingsPort, SharedSettingsSnapshot) {
    let port = SettingsPort::new();
    let mut c = SettingsCandidate::minimal("BTCUSDT");
    c.observation_policy.global_account_ratio_sampler = true;
    let settings = port.apply(c).unwrap();
    (port, settings)
}
pub(super) fn request(sequence: u64) -> Request {
    Request {
        market_family: FuturesMarketFamily::UsdM,
        symbol: AdapterPairIdentity::new("BTCUSDT").unwrap(),
        period_us: GLOBAL_ACCOUNT_PERIOD_US,
        source_revision: 999,
        source_fingerprint: 0,
        sampler_generation: 3,
        request_sequence: sequence,
    }
}
pub(super) fn bound(custody: &PositioningCustody, sequence: u64) -> Request {
    let mut request = request(sequence);
    let p = custody.bind(request).unwrap();
    request.source_revision = p.source_revision;
    request.source_fingerprint = p.source_fingerprint;
    request
}
pub(super) fn response(request: Request) -> Response {
    Response::NotReported {
        request,
        request_started_us: 2_000_000,
        received_at_us: 3_000_000,
    }
}
