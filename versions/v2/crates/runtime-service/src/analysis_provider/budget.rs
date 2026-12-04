//! Bound native-copy allocation before cloning an existing publication.
use v2_runtime_core::{EvidenceMetric, EvidenceSnapshot};
pub(super) fn admits_copy(n: &EvidenceSnapshot) -> bool {
    let mut bytes = std::mem::size_of::<EvidenceSnapshot>() + 16;
    for f in [
        &n.executed_flow,
        &n.liquidity,
        &n.derivatives,
        &n.forced_flow,
        &n.spot_perpetual,
        &n.volatility_activity,
    ] {
        if f.metrics.len() > 64 {
            return false;
        }
        bytes = bytes.saturating_add(
            f.metrics
                .capacity()
                .saturating_mul(std::mem::size_of::<EvidenceMetric>()),
        );
        for text in [&f.source, &f.limitation, &f.definition_version] {
            bytes = bytes.saturating_add(text.capacity());
        }
        for m in &f.metrics {
            bytes = bytes.saturating_add(m.name.capacity());
        }
    }
    bytes <= super::SOURCE_RESERVE_BYTES / 8
}
