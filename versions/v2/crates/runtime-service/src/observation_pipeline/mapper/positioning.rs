//! F1-only admission; unrelated payloads retain their existing predicates.
use super::*;
use v2_market_observation::positioning::quality::GlobalAccountQualityKind;
pub(super) fn supported(observation: &TypedObservation, settings: &SharedSettingsSnapshot) -> bool {
    match observation.payload {
        ObservationPayload::GlobalAccountRatioDetails(v) => {
            settings.schema_version() >= 9 && v.matches_header(&observation.header)
        }
        ObservationPayload::GlobalAccountQuality(v) => {
            (settings.schema_version() >= 9
                || v.kind == GlobalAccountQualityKind::PolicyUpgradeRequired)
                && v.matches_header(&observation.header)
        }
        _ => true,
    }
}
#[cfg(test)]
#[path = "positioning_spec.rs"]
mod spec;
