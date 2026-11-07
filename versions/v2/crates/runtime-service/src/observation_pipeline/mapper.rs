use std::{sync::OnceLock, time::Instant};
use v2_market_data_binance::AggregateTradeCompanion;
use v2_market_observation::{
    DataClass, IdentityProvenance, LimitationCode, MarketFamily, Observation, ObservationFamily,
    ObservationHeader, ObservationPayload, PairIdentity, ProviderSampleIdentity,
    SourceIdentity as ObservationSourceIdentity, SourceRoute, TradeSide, TypedObservation, VenueId,
};
use v2_runtime_core::{
    AggressorSide, MarketEvent, SharedSettingsSnapshot, SourceIdentity as RuntimeSourceIdentity,
    SourceVenue,
};

use super::{
    family_enabled, ingress::ObservationIngressLoss, open_interest_audit::CaptureBinding,
    open_interest_source,
};

#[derive(Clone, Debug)]
pub(crate) struct ObservationWorkItem {
    pub(crate) observation: TypedObservation,
    pub(crate) settings: SharedSettingsSnapshot,
    pub(crate) admitted_at_us: u64,
    pub(crate) capture_binding: CaptureBinding,
}

mod positioning;

static MONOTONIC_EPOCH: OnceLock<Instant> = OnceLock::new();
pub(crate) fn monotonic_now_us() -> u64 {
    MONOTONIC_EPOCH
        .get_or_init(Instant::now)
        .elapsed()
        .as_micros()
        .try_into()
        .unwrap_or(u64::MAX)
}
pub(crate) fn loss_from_trade_companion(value: &AggregateTradeCompanion) -> ObservationIngressLoss {
    ObservationIngressLoss {
        family: ObservationFamily::ExecutedTrade,
        source_generation: value.source_generation,
        provider_sequence: value.aggregate_id,
        event_time_us: value.event_time_us,
        receive_time_us: value.receive_time_us,
    }
}
#[cfg(test)]
pub(crate) fn map_accepted_event(
    event: &MarketEvent,
    settings: &SharedSettingsSnapshot,
) -> Option<ObservationWorkItem> {
    map_accepted_event_with_open_interest_generation(event, settings, 1)
}
pub(crate) fn map_accepted_event_with_open_interest_generation(
    event: &MarketEvent,
    settings: &SharedSettingsSnapshot,
    open_interest_generation: u64,
) -> Option<ObservationWorkItem> {
    let policy = &settings.candidate().observation_policy;
    let observation = match event {
        MarketEvent::AggressorTrade(value) if policy.executed_trade_bridge => Observation::new(
            header_from_source(
                DataClass::DirectMarketEvent,
                ObservationFamily::ExecutedTrade,
                &value.source,
                SourceRoute::FuturesPublicTrade,
                settings,
                [LimitationCode::PayloadIdentityMissing],
            )?,
            ObservationPayload::ExecutedTrade {
                side: side(value.side),
                price: value.price,
                total_quantity: value.quantity,
            },
        ),
        MarketEvent::SpotTrade(value) if policy.executed_trade_bridge => Observation::new(
            header_from_source(
                DataClass::DirectMarketEvent,
                ObservationFamily::ExecutedTrade,
                &value.source,
                SourceRoute::SpotPublicTrade,
                settings,
                [LimitationCode::PayloadIdentityMissing],
            )?,
            ObservationPayload::ExecutedTrade {
                side: side(value.side),
                price: value.price,
                total_quantity: value.quantity,
            },
        ),
        MarketEvent::MarkPrice(value) if policy.reference_price_bridge => Observation::new(
            header_from_route(
                DataClass::ProviderAggregateSample,
                ObservationFamily::ReferencePrice,
                &value.symbol,
                value.exchange_time_us,
                value.received_time_us,
                SourceRoute::MarkPrice,
                settings,
            )?,
            ObservationPayload::ReferencePrice {
                mark_price: value.mark_price,
                index_price: None,
                estimated_settle_price: None,
                funding_rate: None,
                next_funding_time_us: None,
            },
        ),
        MarketEvent::ReferencePrice(value) if policy.reference_price_bridge => Observation::new(
            header_from_source(
                DataClass::ProviderAggregateSample,
                ObservationFamily::ReferencePrice,
                &value.source,
                SourceRoute::MarkPrice,
                settings,
                [LimitationCode::PayloadIdentityMissing],
            )?,
            ObservationPayload::ReferencePrice {
                mark_price: value.mark_price,
                index_price: value.index_price,
                estimated_settle_price: value.estimated_settle_price,
                funding_rate: value.funding_rate,
                next_funding_time_us: value.next_funding_time_us,
            },
        ),
        MarketEvent::OpenInterest(value) if policy.current_open_interest_bridge => {
            open_interest_source::map_current_open_interest(
                value,
                settings,
                open_interest_generation,
            )?
        }
        MarketEvent::Liquidation(value) if policy.forced_liquidation_bridge => Observation::new(
            header_from_source(
                DataClass::DirectMarketEvent,
                ObservationFamily::ForcedLiquidation,
                &value.source,
                SourceRoute::ForcedLiquidation,
                settings,
                if value.partial_coverage {
                    Some(LimitationCode::PartialProviderCoverage)
                } else {
                    None
                },
            )?,
            ObservationPayload::ForcedLiquidation {
                side: side(value.side),
                price: value.price,
                original_quantity: value.original_quantity,
                filled_quantity: value.filled_quantity,
                partial_coverage: value.partial_coverage,
            },
        ),
        _ => return None,
    };
    Some(ObservationWorkItem {
        observation,
        settings: settings.clone(),
        admitted_at_us: monotonic_now_us(),
        capture_binding: CaptureBinding::unbound(),
    })
}
pub(crate) fn direct_work_item(
    observation: TypedObservation,
    settings: &SharedSettingsSnapshot,
) -> Option<ObservationWorkItem> {
    let header = observation.header;
    let source = header.sample.source;
    if source.source_generation == 0
        || source.settings_revision != settings.revision()
        || source.settings_fingerprint != settings.fingerprint()
        || source.pair.as_str() != settings.candidate().pair().as_str()
        || header.family != observation.payload.family()
        || header.data_class != observation.payload.data_class()
        || !family_enabled(header.family, settings)
        || !positioning::supported(&observation, settings)
        || !quality_matches_header(&observation)
    {
        return None;
    }
    Some(ObservationWorkItem {
        observation,
        settings: settings.clone(),
        admitted_at_us: monotonic_now_us(),
        capture_binding: CaptureBinding::unbound(),
    })
}
fn quality_matches_header(observation: &TypedObservation) -> bool {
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
pub(crate) fn loss_from_observation(observation: &TypedObservation) -> ObservationIngressLoss {
    let sample = observation.header.sample;
    ObservationIngressLoss {
        family: observation.header.family,
        source_generation: sample.source.source_generation,
        provider_sequence: sample.provider_sequence,
        event_time_us: sample.event_time_us,
        receive_time_us: sample.receive_time_us,
    }
}
fn header_from_source(
    data_class: DataClass,
    family: ObservationFamily,
    source: &RuntimeSourceIdentity,
    route: SourceRoute,
    settings: &SharedSettingsSnapshot,
    limitations: impl IntoIterator<Item = LimitationCode>,
) -> Option<ObservationHeader> {
    if source.source_revision != settings.revision()
        || source.source_fingerprint != settings.fingerprint()
    {
        return None;
    }
    let market_family = match source.venue {
        SourceVenue::FuturesPerpetual => MarketFamily::UsdM,
        SourceVenue::Spot => MarketFamily::Spot,
    };
    let identity = ObservationSourceIdentity::new(
        VenueId::Binance,
        market_family,
        PairIdentity::new(&source.instrument).ok()?,
        route,
        IdentityProvenance::CompatibilityRoute,
        1,
        source.source_revision,
        source.source_fingerprint,
    );
    let sample = ProviderSampleIdentity::new(
        identity,
        source.sequence,
        source.event_time_us,
        source.receive_time_us,
    )
    .ok()?;
    Some(ObservationHeader::new(
        data_class,
        family,
        sample,
        limitations,
    ))
}
#[allow(clippy::too_many_arguments)]
fn header_from_route(
    data_class: DataClass,
    family: ObservationFamily,
    pair: &str,
    event_time_us: u64,
    receive_time_us: u64,
    route: SourceRoute,
    settings: &SharedSettingsSnapshot,
) -> Option<ObservationHeader> {
    let identity = ObservationSourceIdentity::new(
        VenueId::Binance,
        MarketFamily::UsdM,
        PairIdentity::new(pair).ok()?,
        route,
        IdentityProvenance::RouteConfigured,
        1,
        settings.revision(),
        settings.fingerprint(),
    );
    let sample =
        ProviderSampleIdentity::new(identity, event_time_us, event_time_us, receive_time_us)
            .ok()?;
    Some(ObservationHeader::new(
        data_class,
        family,
        sample,
        [LimitationCode::PayloadIdentityMissing],
    ))
}
const fn side(value: AggressorSide) -> TradeSide {
    match value {
        AggressorSide::Buy => TradeSide::Buy,
        AggressorSide::Sell => TradeSide::Sell,
    }
}
#[cfg(test)]
#[path = "mapper_positioning_spec.rs"]
mod positioning_spec;
