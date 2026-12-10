//! Live producer capability; portable provenance labels cannot construct this token.
use super::{
    ObservationPipeline,
    ingress::{IngressOutcome, ObservationIngress, point_currency::PointRole},
    mapper::{self, ObservationWorkItem, PointContext},
};
use crate::market_worker_open_interest::slot::CurrentOiSourceBinding;
use std::sync::Arc;
use v2_market_data_binance::{MarkPriceCompanion, MarkPriceFrame};
use v2_market_observation::{PointProducerKind, PointTimeBasis, TypedObservation};
use v2_runtime_core::{MarketEvent, SharedSettingsSnapshot};

pub(super) struct VerifiedPointProducer<'a> {
    expected: TypedObservation,
    settings: &'a SharedSettingsSnapshot,
    kind: PointProducerKind,
    role: PointRole,
    time_basis: PointTimeBasis,
}
impl VerifiedPointProducer<'_> {
    pub(super) fn matches(
        &self,
        item: &ObservationWorkItem,
        settings: &SharedSettingsSnapshot,
    ) -> bool {
        Arc::ptr_eq(&item.settings, settings)
            && Arc::ptr_eq(self.settings, settings)
            && item.observation == self.expected
    }
    pub(super) fn kind(&self) -> PointProducerKind {
        self.kind
    }
    pub(super) fn role(&self) -> PointRole {
        self.role
    }
    pub(super) fn time_basis(&self) -> PointTimeBasis {
        self.time_basis
    }
}

fn bind(
    mut item: ObservationWorkItem,
    ingress: &ObservationIngress,
    kind: PointProducerKind,
    role: PointRole,
    time_basis: PointTimeBasis,
) -> Option<ObservationWorkItem> {
    let settings = item.settings.clone();
    let proof = VerifiedPointProducer {
        expected: item.observation,
        settings: &settings,
        kind,
        role,
        time_basis,
    };
    item.point = PointContext::bind_once(&ingress.point_currency, &item, proof)?;
    Some(item)
}

#[cfg(test)]
pub(super) fn mark_item(
    ingress: &ObservationIngress,
    event: &MarketEvent,
    context: MarkPriceCompanion,
    settings: &SharedSettingsSnapshot,
) -> Option<ObservationWorkItem> {
    mark_item_with_time(
        ingress,
        event,
        context,
        Some(v2_market_data_binance::source_time::SourceTimeEvidence::unknown()),
        settings,
    )
}
/// Validate the actual captured frame before mapping once and binding its local ingress.
pub(super) fn mark_item_with_time(
    ingress: &ObservationIngress,
    event: &MarketEvent,
    context: MarkPriceCompanion,
    time: Option<v2_market_data_binance::source_time::SourceTimeEvidence>,
    settings: &SharedSettingsSnapshot,
) -> Option<ObservationWorkItem> {
    if !super::mark_transport::configured_origin(event, context, settings)
        || context.source_generation == 0
        || context.frame.event_time_us > context.frame.receive_time_us
        || MarkPriceFrame::from_event(event) != Some(context.frame)
    {
        return None;
    }
    let mut item = mapper::map_accepted_event_with_open_interest_generation(event, settings, 1)?;
    if let v2_market_observation::ObservationPayload::ReferencePrice {
        mark_price,
        index_price,
        estimated_settle_price,
        funding_rate,
        ..
    } = item.observation.payload
    {
        if !mark_price.is_finite()
            || mark_price <= 0.0
            || index_price.is_some_and(|p| !p.is_finite() || p <= 0.0)
            || estimated_settle_price.is_some_and(|p| !p.is_finite() || p <= 0.0)
            || funding_rate.is_some_and(|r| !r.is_finite())
        {
            return None;
        }
    }
    item.observation.header.sample.source.source_generation = context.source_generation;
    bind(
        item,
        ingress,
        PointProducerKind::StreamingMark,
        PointRole::Mark,
        super::point_time::mark(context, time)?,
    )
}

#[cfg(test)]
pub(super) fn oi_item(
    ingress: &ObservationIngress,
    event: &MarketEvent,
    source: &CurrentOiSourceBinding,
    settings: &SharedSettingsSnapshot,
) -> Option<ObservationWorkItem> {
    oi_item_with_time(ingress, event, source, None, settings)
}
/// The source binding comes from a successfully created source instance, not a counter lookup.
pub(super) fn oi_item_with_time(
    ingress: &ObservationIngress,
    event: &MarketEvent,
    source: &CurrentOiSourceBinding,
    time: Option<v2_market_data_binance::source_time::SourceTimeEvidence>,
    settings: &SharedSettingsSnapshot,
) -> Option<ObservationWorkItem> {
    if !source.matches_settings(settings) || !matches!(event, MarketEvent::OpenInterest(_)) {
        return None;
    }
    let item = mapper::map_accepted_event_with_open_interest_generation(
        event,
        settings,
        source.generation(),
    )?;
    if item.observation.header.sample.event_time_us > item.observation.header.sample.receive_time_us
    {
        return None;
    }
    bind(
        item,
        ingress,
        PointProducerKind::CurrentOpenInterest,
        PointRole::Oi,
        super::point_time::oi(event, time)?,
    )
}

/// Quality has its own sequence and never obtains a data-admission stamp.
pub(super) fn oi_quality_item(
    ingress: &ObservationIngress,
    status: &v2_market_data_binance::OpenInterestStatus,
    source: &CurrentOiSourceBinding,
    settings: &SharedSettingsSnapshot,
    sequence: u64,
    now: u64,
) -> Option<ObservationWorkItem> {
    if !source.matches_settings(settings) {
        return None;
    }
    let observation = super::open_interest_source::map_current_quality(
        status,
        settings,
        source.generation(),
        sequence,
        now,
    )?;
    let item = mapper::direct_work_item(observation, settings)?;
    bind(
        item,
        ingress,
        PointProducerKind::CurrentOpenInterestQuality,
        PointRole::Oi,
        PointTimeBasis::LocalObservation,
    )
}

impl ObservationPipeline {
    pub(crate) fn try_publish_accepted_open_interest(
        &self,
        event: &MarketEvent,
        source: CurrentOiSourceBinding,
        time: Option<v2_market_data_binance::source_time::SourceTimeEvidence>,
        settings: &SharedSettingsSnapshot,
    ) -> IngressOutcome {
        let Ok(active) = self.active.try_read() else {
            return IngressOutcome::Unavailable;
        };
        let Some(plan) = active.as_ref() else {
            return IngressOutcome::Unavailable;
        };
        let Some(active) = plan.active.as_ref().filter(|a| !a.unavailable()) else {
            return IngressOutcome::Unavailable;
        };
        if !Arc::ptr_eq(&plan.settings, settings) {
            return super::refusals::open_interest(&active.ingress, event, &source, time, settings);
        }
        oi_item_with_time(&active.ingress, event, &source, time, settings)
            .map_or(IngressOutcome::Unavailable, |item| {
                active.ingress.try_publish(item)
            })
    }
}
mod applied;
pub(super) use applied::AppliedPoint;
#[cfg(test)]
#[path = "point_transport_spec.rs"]
mod spec;
