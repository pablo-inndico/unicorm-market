//! Validate captured source identity once before observing physical socket epochs.
use super::{ingress::ObservationIngress, mark_transport};
use v2_market_data_binance::{
    AggregateTradeCompanion, AggregateTradeRejectionBoundary, FuturesMarketFamily,
    FuturesStreamRoute, MarkPriceCompanion, MarkPriceFrame,
    source_time::{SourceTimeBasis, SourceTimeEvidence},
};
use v2_market_observation::{MarketFamily, ObservationFamily, TypedObservation};
use v2_runtime_core::{AggressorSide, MarketEvent, SharedSettingsSnapshot, SourceVenue};

pub(super) struct CapturedMarketEpoch<'a> {
    settings: &'a SharedSettingsSnapshot,
    epoch: u64,
}
impl CapturedMarketEpoch<'_> {
    pub fn observe(&self, ingress: &ObservationIngress) -> bool {
        ingress.observe_market_epoch(MarketFamily::UsdM, self.epoch, self.settings)
    }
}
pub(super) fn mark<'a>(
    event: &MarketEvent,
    value: MarkPriceCompanion,
    time: Option<SourceTimeEvidence>,
    settings: &'a SharedSettingsSnapshot,
) -> Option<CapturedMarketEpoch<'a>> {
    if !mark_transport::configured_origin(event, value, settings)
        || value.source_generation == 0
        || value.frame.event_time_us > value.frame.receive_time_us
        || MarkPriceFrame::from_event(event) != Some(value.frame)
        || !matches!(
            time?.basis_for_mark(value),
            Some(SourceTimeBasis::Provider | SourceTimeBasis::ReceiveFallback)
        )
    {
        return None;
    }
    Some(CapturedMarketEpoch {
        settings,
        epoch: value.source_generation,
    })
}
pub(super) fn trade<'a>(
    event: &MarketEvent,
    value: &AggregateTradeCompanion,
    settings: &'a SharedSettingsSnapshot,
) -> Option<CapturedMarketEpoch<'a>> {
    let MarketEvent::AggressorTrade(event) = event else {
        return None;
    };
    if value.route != FuturesStreamRoute::Market
        || value.market_family != FuturesMarketFamily::UsdM
        || value.source_generation == 0
        || value.aggregate_id == 0
        || value.source_revision != settings.revision()
        || value.source_fingerprint != settings.fingerprint()
        || value.pair.as_str() != settings.pair().as_str()
        || event.source.venue != SourceVenue::FuturesPerpetual
        || event.source.instrument != value.pair.as_str()
        || event.source.source_revision != settings.revision()
        || event.source.source_fingerprint != settings.fingerprint()
        || event.source.sequence != value.aggregate_id
        || event.source.event_time_us != value.event_time_us
        || event.source.receive_time_us != value.receive_time_us
        || value.event_time_us > value.receive_time_us
        || event.price.to_bits() != value.price.to_bits()
        || event.quantity.to_bits() != value.total_quantity.to_bits()
        || !matches!(
            (event.side, value.buyer_is_maker),
            (AggressorSide::Buy, false) | (AggressorSide::Sell, true)
        )
        || !value.price.is_finite()
        || value.price <= 0.0
        || !value.total_quantity.is_finite()
        || value.total_quantity < 0.0
        || value
            .non_rpi_quantity
            .is_some_and(|q| !q.is_finite() || q < 0.0 || q > value.total_quantity)
    {
        return None;
    }
    Some(CapturedMarketEpoch {
        settings,
        epoch: value.source_generation,
    })
}
/// A refusal can identify its own trade loss without certifying a healthy transport.
pub(super) fn trade_refusal(
    event: &MarketEvent,
    value: &AggregateTradeRejectionBoundary,
    settings: &SharedSettingsSnapshot,
) -> Option<v2_market_observation::SourceIdentity> {
    let MarketEvent::AggressorTrade(event) = event else {
        return None;
    };
    if value.route != FuturesStreamRoute::Market
        || value.source_generation == 0
        || value
            .pair
            .is_none_or(|pair| pair.as_str() != settings.pair().as_str())
        || event.source.venue != SourceVenue::FuturesPerpetual
        || event.source.instrument != settings.pair().as_str()
        || event.source.source_revision != settings.revision()
        || event.source.source_fingerprint != settings.fingerprint()
        || event.source.sequence != value.provider_sequence
        || event.source.event_time_us != value.event_time_us
        || event.source.receive_time_us != value.receive_time_us
        || value.event_time_us > value.receive_time_us
    {
        return None;
    }
    Some(v2_market_observation::SourceIdentity::new(
        v2_market_observation::VenueId::Binance,
        match value.market_family {
            FuturesMarketFamily::UsdM => MarketFamily::UsdM,
            FuturesMarketFamily::CoinM => MarketFamily::CoinM,
        },
        v2_market_observation::PairIdentity::new(settings.pair().as_str()).ok()?,
        v2_market_observation::SourceRoute::FuturesPublicTrade,
        v2_market_observation::IdentityProvenance::RouteConfigured,
        value.source_generation,
        settings.revision(),
        settings.fingerprint(),
    ))
}
/// Called only with the already validated enriched liquidation mapping.
pub(super) fn liquidation<'a>(
    mapped: &TypedObservation,
    settings: &'a SharedSettingsSnapshot,
) -> Option<CapturedMarketEpoch<'a>> {
    let source = mapped.header.sample.source;
    if mapped.header.family != ObservationFamily::ForcedLiquidation
        || source.market_family != MarketFamily::UsdM
        || source.source_generation == 0
        || source.settings_revision != settings.revision()
        || source.settings_fingerprint != settings.fingerprint()
        || source.pair.as_str() != settings.pair().as_str()
    {
        return None;
    }
    Some(CapturedMarketEpoch {
        settings,
        epoch: source.source_generation,
    })
}
/// Publication qualification only; keep observed facts/counts and never recompute rates.
pub(super) fn qualify_liquidation(
    input: Option<v2_market_observation::liquidation::LiquidationObservationSnapshot>,
    ingress: &super::ingress::ObservationIngressSnapshot,
    settings: &SharedSettingsSnapshot,
) -> Option<v2_market_observation::liquidation::LiquidationObservationSnapshot> {
    let mut snapshot = input?;
    if snapshot
        .window
        .source
        .is_some_and(|source| !ingress.market.is_some_and(|read| read.allows(source)))
    {
        let mut flags = v2_market_observation::LimitationSet::default();
        flags.insert(v2_market_observation::LimitationCode::SourceUnavailable);
        snapshot.window = v2_market_observation::liquidation::qualify_liquidation_view(
            snapshot.window,
            settings,
            flags,
        );
    }
    Some(snapshot)
}
