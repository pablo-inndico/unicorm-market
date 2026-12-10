use crate::observation::ObservationRecord;
use v2_market_observation::{
    IdentityProvenance, MarketFamily, MetricId, ObservationPayload as O, PointProducerKind as P,
    PointTimeBasis as T, SourceRoute,
};

pub(crate) fn validate(row: &ObservationRecord) -> Result<(), String> {
    let Some(context) = row.input_context.as_deref() else {
        return Ok(());
    };
    if context.recorded_at_us == 0 {
        return Err("recorded input clock is absent".into());
    }
    let payload = row.observation.payload;
    let sample = row.observation.header.sample;
    if context.quality_application.is_some() && !matches!(payload, O::OpenInterestSourceQuality(_))
    {
        return Err("quality application attached to a market input".into());
    }
    if context.quality_application == Some(super::RecordedQualityApplication::Refused)
        && matches!(payload, O::OpenInterestSourceQuality(q)
            if q.family == v2_market_observation::ObservationFamily::HistoricalOpenInterest)
    {
        return Err("historical quality cannot claim a refused application".into());
    }
    if let Some(point) = context.point {
        if sample.source.source_generation == 0 {
            return Err("bound point producer has no generation".into());
        }
        let data = match (point.producer, payload) {
            (P::StreamingMark, O::ReferencePrice { .. })
                if sample.source.route == SourceRoute::MarkPrice
                    && sample.source.market_family == MarketFamily::UsdM =>
            {
                true
            }
            (P::CurrentOpenInterest, O::CurrentOpenInterest { .. })
                if sample.source.route == SourceRoute::CurrentOpenInterest
                    && sample.source.market_family == MarketFamily::UsdM =>
            {
                true
            }
            (P::CurrentOpenInterestQuality, O::OpenInterestSourceQuality(q))
                if q.family == v2_market_observation::ObservationFamily::CurrentOpenInterest
                    && sample.source.route == SourceRoute::CurrentOpenInterest
                    && sample.source.market_family == MarketFamily::UsdM =>
            {
                false
            }
            _ => return Err("recorded point producer does not match input role".into()),
        };
        if data {
            if point.gap_revision.is_none()
                || point.scope_gap_revision.is_none()
                || point.time_basis == T::LocalObservation
                || point.scope_gap_revision > point.gap_revision
                || (point.time_basis == T::ReceiveFallback
                    && sample.event_time_us != sample.receive_time_us)
            {
                return Err("invalid original point clock or gap evidence".into());
            }
        } else if point.gap_revision.is_some()
            || point.scope_gap_revision.is_some()
            || point.time_basis != T::LocalObservation
        {
            return Err("local quality cannot claim market input gap evidence".into());
        }
    }
    if let Some(rpi) = context.rpi {
        let source = sample.source;
        if !matches!(payload, O::ExecutedTradeRpi { .. })
            || source.market_family != MarketFamily::UsdM
            || source.route != SourceRoute::FuturesPublicTrade
            || source.provenance == IdentityProvenance::CompatibilityRoute
            || source.source_generation == 0
            || rpi.window_us == 0
            || rpi.capacity == 0
            || rpi.application_ordinal == Some(0)
            || row.metrics.len() != 2
        {
            return Err("invalid recorded RPI application context".into());
        }
        let [quantity, share] = row.metrics.as_ref() else {
            unreachable!("checked length");
        };
        if quantity.identity.metric != MetricId::RpiExecutedQuantity
            || share.identity.metric != MetricId::RpiExecutedShare
            || quantity.identity.formula != rpi.quantity_formula
            || share.identity.formula != rpi.share_formula
            || quantity.identity.window_us != rpi.window_us
            || share.identity.window_us != rpi.window_us
        {
            return Err("RPI metric policy differs from recorded application".into());
        }
    }
    Ok(())
}
