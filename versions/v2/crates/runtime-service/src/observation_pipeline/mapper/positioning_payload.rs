use super::*;
pub(super) fn quality_matches_header(observation: &TypedObservation) -> bool {
    match observation.payload {
        ObservationPayload::LiquidationAssessment { .. } => false,
        ObservationPayload::ForcedLiquidationDetails(value) => {
            observation.header.sample.source.market_family == MarketFamily::UsdM
                && value.matches_header(&observation.header)
        }
        ObservationPayload::ReferenceSourceQuality(quality) => {
            quality.is_semantically_valid()
                && quality.identity == observation.header.sample
                && quality.limitations == observation.header.limitations
        }
        ObservationPayload::OpenInterestSourceQuality(quality) => {
            quality.is_semantically_valid()
                && quality.identity == observation.header.sample
                && quality.limitations == observation.header.limitations
        }
        _ => true,
    }
}
pub(super) fn top_position_supported(o: &TypedObservation, s: &SharedSettingsSnapshot) -> bool {
    match o.payload {
 ObservationPayload::TopTraderPositionRatioDetails(v)=>s.schema_version()>=9 && v.matches_header(&o.header),
 ObservationPayload::TopTraderPositionQuality(v)=>(s.schema_version()>=9 || v.kind==v2_market_observation::positioning::top_position::quality::TopTraderPositionQualityKind::PolicyUpgradeRequired) && v.matches_header(&o.header),
 _=>true,
 }
}
