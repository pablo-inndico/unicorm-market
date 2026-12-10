//! Post-canonical raw-fact handoff, independent of metric and storage readiness.
use super::{
    ObservationPipeline,
    ingress::{IngressOutcome, ObservationIngressLoss},
    mapper,
};
use v2_market_data_binance::{
    FuturesMarketFamily,
    liquidation::{
        LiquidationCompanionDisposition as Disposition, LiquidationQuantityUnit as AdapterUnit,
        LiquidationSide as AdapterSide, LiquidationStatus as AdapterStatus,
    },
};
use v2_market_observation::{liquidation::*, *};
use v2_runtime_core::{MarketEvent, SharedSettingsSnapshot, SourceVenue};

pub(crate) fn restamp(value: &mut Option<Disposition>, s: &SharedSettingsSnapshot) {
    let Some(v) = value else {
        return;
    };
    let (revision, fingerprint) = match v {
        Disposition::Available(v) => (&mut v.source_revision, &mut v.source_fingerprint),
        Disposition::Rejected(v) => (&mut v.source_revision, &mut v.source_fingerprint),
    };
    *revision = s.revision();
    *fingerprint = s.fingerprint();
}
fn configured_origin(event: &MarketEvent, value: Disposition, s: &SharedSettingsSnapshot) -> bool {
    if matches!(value, Disposition::Rejected(v) if v.reason == v2_market_data_binance::liquidation::LiquidationRejection::IdentityMismatch)
    {
        return false;
    }
    let route = match value {
        Disposition::Available(v) => v.route,
        Disposition::Rejected(v) => v.route,
    };
    if route != v2_market_data_binance::FuturesStreamRoute::Market {
        return false;
    }
    let MarketEvent::Liquidation(e) = event else {
        return false;
    };
    let (symbol, pair, family, generation, revision, fingerprint, received) = match value {
        Disposition::Available(v) => (
            Some(v.symbol),
            Some(v.pair),
            v.market_family,
            v.source_generation,
            v.source_revision,
            v.source_fingerprint,
            v.receive_time_us,
        ),
        Disposition::Rejected(v) => (
            v.symbol,
            v.pair,
            v.market_family,
            v.source_generation,
            v.source_revision,
            v.source_fingerprint,
            v.receive_time_us,
        ),
    };
    e.source.venue == SourceVenue::FuturesPerpetual
        && e.source.instrument == s.pair().as_str()
        && symbol.is_some_and(|v| v.as_str() == e.source.instrument)
        && pair.is_some_and(|v| v.as_str() == s.pair().as_str())
        && family == FuturesMarketFamily::UsdM
        && generation > 0
        && revision == s.revision()
        && fingerprint == s.fingerprint()
        && e.source.source_revision == revision
        && e.source.source_fingerprint == fingerprint
        && e.source.receive_time_us == received
}
pub(super) fn map(
    event: &MarketEvent,
    value: Disposition,
    s: &SharedSettingsSnapshot,
) -> Option<TypedObservation> {
    if !configured_origin(event, value, s) {
        return None;
    }
    let (MarketEvent::Liquidation(e), Disposition::Available(v)) = (event, value) else {
        return None;
    };
    if v.quantity_unit != AdapterUnit::BaseAsset
        || !e.partial_coverage
        || e.price.to_bits() != v.order_price.to_bits()
        || e.original_quantity.to_bits() != v.original_quantity.to_bits()
        || e.filled_quantity.to_bits() != v.filled_quantity.to_bits()
        || e.source.event_time_us != v.trade_time_us
        || e.source.sequence != v.trade_time_us
        || !matches!(
            (e.side, v.side),
            (v2_runtime_core::AggressorSide::Buy, AdapterSide::Buy)
                | (v2_runtime_core::AggressorSide::Sell, AdapterSide::Sell)
        )
    {
        return None;
    }
    let d = LiquidationDetails {
        instrument: LiquidationInstrument::new(v.symbol.as_str()).ok()?,
        side: match v.side {
            AdapterSide::Buy => LiquidationOrderSide::Buy,
            AdapterSide::Sell => LiquidationOrderSide::Sell,
        },
        status: match v.status {
            AdapterStatus::New => LiquidationOrderStatus::New,
            AdapterStatus::PartiallyFilled => LiquidationOrderStatus::PartiallyFilled,
            AdapterStatus::Filled => LiquidationOrderStatus::Filled,
            AdapterStatus::Canceled => LiquidationOrderStatus::Canceled,
            AdapterStatus::Rejected => LiquidationOrderStatus::Rejected,
            AdapterStatus::Expired => LiquidationOrderStatus::Expired,
            AdapterStatus::ExpiredInMatch => LiquidationOrderStatus::ExpiredInMatch,
        },
        quantity_unit: LiquidationQuantityUnit::BaseAsset,
        order_price: v.order_price,
        average_price: v.average_price,
        original_quantity: v.original_quantity,
        last_filled_quantity: v.last_filled_quantity,
        filled_quantity: v.filled_quantity,
        trade_time_us: v.trade_time_us,
    };
    let source = SourceIdentity::new(
        VenueId::Binance,
        MarketFamily::UsdM,
        PairIdentity::new(v.pair.as_str()).ok()?,
        SourceRoute::ForcedLiquidation,
        if v.payload_identity_missing {
            IdentityProvenance::RouteConfigured
        } else {
            IdentityProvenance::PayloadVerified
        },
        v.source_generation,
        s.revision(),
        s.fingerprint(),
    );
    let header = ObservationHeader::new(
        DataClass::DirectMarketEvent,
        ObservationFamily::ForcedLiquidation,
        ProviderSampleIdentity::new(source, 0, v.event_time_us, v.receive_time_us).ok()?,
        [
            Some(LimitationCode::PartialProviderCoverage),
            v.payload_identity_missing
                .then_some(LimitationCode::PayloadIdentityMissing),
        ]
        .into_iter()
        .flatten(),
    );
    d.matches_header(&header).then_some(Observation::new(
        header,
        ObservationPayload::ForcedLiquidationDetails(d),
    ))
}
impl ObservationPipeline {
    pub(crate) fn try_publish_accepted_liquidation(
        &self,
        event: &MarketEvent,
        value: Disposition,
        s: &SharedSettingsSnapshot,
    ) -> IngressOutcome {
        let Ok(guard) = self.active.try_read() else {
            return IngressOutcome::Unavailable;
        };
        let Some(plan) = guard.as_ref() else {
            return IngressOutcome::Unavailable;
        };
        let Some(active) = plan.active.as_ref().filter(|a| !a.unavailable()) else {
            return IngressOutcome::Unavailable;
        };
        if !std::sync::Arc::ptr_eq(&plan.settings, s) {
            return super::refusals::liquidation(&active.ingress, event, value, s);
        }
        admit_to(&active.ingress, event, value, s)
    }
}
/// Existing ingress owns delivery and Full/Disconnected accounting exactly once.
pub(super) fn admit_to(
    ingress: &super::ingress::ObservationIngress,
    event: &MarketEvent,
    value: Disposition,
    s: &SharedSettingsSnapshot,
) -> IngressOutcome {
    if !configured_origin(event, value, s) {
        return IngressOutcome::Unavailable;
    }
    if let Some(observation) = map(event, value, s) {
        let Some(origin) = super::physical_transport::liquidation(&observation, s) else {
            return IngressOutcome::Unavailable;
        };
        if !origin.observe(ingress) || !s.candidate().observation_policy.forced_liquidation_bridge {
            return IngressOutcome::Unavailable;
        }
        return mapper::direct_work_item(observation, s)
            .map_or(IngressOutcome::Unavailable, |item| {
                ingress.try_publish(item)
            });
    }
    if !s.candidate().observation_policy.forced_liquidation_bridge {
        return IngressOutcome::Unavailable;
    }
    let (generation, time, received) = match value {
        Disposition::Available(v) => (v.source_generation, v.event_time_us, v.receive_time_us),
        Disposition::Rejected(v) => (v.source_generation, v.event_time_us, v.receive_time_us),
    };
    let (pair, revision, fingerprint) = match value {
        Disposition::Available(v) => (Some(v.pair), v.source_revision, v.source_fingerprint),
        Disposition::Rejected(v) => (v.pair, v.source_revision, v.source_fingerprint),
    };
    let Some(pair) = pair.and_then(|p| PairIdentity::new(p.as_str()).ok()) else {
        return IngressOutcome::Unavailable;
    };
    let source = SourceIdentity::new(
        VenueId::Binance,
        MarketFamily::UsdM,
        pair,
        SourceRoute::ForcedLiquidation,
        IdentityProvenance::RouteConfigured,
        generation,
        revision,
        fingerprint,
    );
    ingress.record_scoped_liquidation_loss(
        ObservationIngressLoss {
            family: ObservationFamily::ForcedLiquidation,
            source_generation: generation,
            provider_sequence: 0,
            event_time_us: if time <= received { time } else { 0 },
            receive_time_us: received,
        },
        source,
        s,
    );
    IngressOutcome::Unavailable
}

#[cfg(test)]
#[path = "liquidation_spec.rs"]
mod spec;
#[cfg(test)]
#[path = "liquidation/worker_spec.rs"]
mod worker_spec;

#[cfg(all(test, unix))]
#[path = "liquidation/port_validation.rs"]
pub(crate) mod port_validation;

#[cfg(test)]
#[test]
fn actual_rich_refusal_preserves_scoped_quality_with_recording_disabled() {
    let settings = spec::settings();
    let envelope = spec::envelope(&settings);
    let Disposition::Available(mut value) = envelope.liquidation.unwrap() else {
        unreachable!()
    };
    let (ingress, mut receiver) = super::ingress::ObservationIngress::bounded(settings.clone());
    value.average_price = f64::NAN;
    assert_eq!(
        admit_to(
            &ingress,
            &envelope.event,
            Disposition::Available(value),
            &settings
        ),
        IngressOutcome::Unavailable
    );
    let loss = ingress.liquidation_loss().unwrap().snapshot().unwrap();
    assert_eq!(loss.generation, value.source_generation);
    assert_eq!(loss.receive_time_us, value.receive_time_us);
    assert_eq!(loss.opaque_generation, 0);
    assert!(receiver.try_next().is_none());
    assert!(ingress.take_bound_losses().items.is_empty());
    assert_eq!(
        ingress
            .snapshot()
            .family(ObservationFamily::ForcedLiquidation)
            .unwrap()
            .drops,
        1
    );
}
