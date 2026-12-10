//! Header validation retained beside the codec; F2 uses its own population checks.
use super::*;

pub(super) fn quality_header_matches(observation: TypedObservation) -> bool {
    match observation.payload {
        ObservationPayload::TopTraderPositionRatioDetails(v) => {
            v.matches_header(&observation.header)
        }
        ObservationPayload::TopTraderPositionQuality(v) => v.matches_header(&observation.header),
        ObservationPayload::TopTraderAccountRatioDetails(v) => {
            v.matches_header(&observation.header)
        }
        ObservationPayload::TopTraderAccountQuality(v) => v.matches_header(&observation.header),
        ObservationPayload::GlobalAccountQuality(value) => {
            value.matches_header(&observation.header)
        }
        ObservationPayload::GlobalAccountRatioDetails(value) => {
            value.matches_header(&observation.header)
        }
        ObservationPayload::ForcedLiquidationDetails(value) => {
            value.matches_header(&observation.header)
        }
        ObservationPayload::ReferenceSourceQuality(value) => {
            value.is_semantically_valid()
                && value.family == observation.header.family
                && value.identity == observation.header.sample
                && value.limitations == observation.header.limitations
        }
        ObservationPayload::OpenInterestSourceQuality(value) => {
            value.is_semantically_valid()
                && value.family == observation.header.family
                && value.identity == observation.header.sample
                && value.limitations == observation.header.limitations
        }
        _ => true,
    }
}
