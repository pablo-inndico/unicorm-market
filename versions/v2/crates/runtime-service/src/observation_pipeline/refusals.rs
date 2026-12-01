//! Validate negative lineage against its original complete Settings snapshot.
use super::{
    ingress::{IngressOutcome, ObservationIngress, ObservationIngressLoss},
    mapper, physical_transport, rpi_trade,
};
use v2_market_data_binance::{
    AggregateTradeCompanionDisposition as Trade, AggregateTradeRejectionBoundary,
    MarkPriceCompanion, source_time::SourceTimeEvidence,
};
use v2_market_dataset::ObservationLossSource;
use v2_market_observation::ObservationFamily;
use v2_runtime_core::{MarketEvent, SharedSettingsSnapshot};

#[cfg(test)]
impl super::ObservationPipeline {
    pub(crate) fn refusal_lineage_for_test(
        &self,
    ) -> Option<Vec<(ObservationIngressLoss, Option<ObservationLossSource>, bool)>> {
        let active = self.active.try_read().ok()?;
        Some(
            active
                .as_ref()?
                .active
                .as_ref()?
                .ingress
                .refusal_lineage_for_test(),
        )
    }
}

pub(super) fn trade_refusal(
    ingress: &ObservationIngress,
    event: &MarketEvent,
    boundary: &AggregateTradeRejectionBoundary,
    settings: &SharedSettingsSnapshot,
    foreign: bool,
) {
    let Some(source) = physical_transport::trade_refusal(event, boundary, settings) else {
        return;
    };
    let loss = ObservationIngressLoss {
        family: ObservationFamily::ExecutedTrade,
        source_generation: boundary.source_generation,
        provider_sequence: boundary.provider_sequence,
        event_time_us: boundary.event_time_us,
        receive_time_us: boundary.receive_time_us,
    };
    // Only a current, supported namespace may invalidate its own currency.
    if !foreign && ingress.record_scoped_trade_loss(loss, source, settings) {
        return;
    }
    if let Some(scope) = ObservationLossSource::route_only(source) {
        ingress.record_refusal(loss, scope, settings);
    }
}

pub(super) fn accepted(
    ingress: &ObservationIngress,
    event: &MarketEvent,
    companion: Option<Trade>,
    settings: &SharedSettingsSnapshot,
) {
    let item = match companion {
        Some(Trade::Available(value)) => {
            if physical_transport::trade(event, &value, settings).is_none() {
                return;
            }
            rpi_trade::map_aggregate_trade_companion(&value, settings)
        }
        Some(Trade::Rejected(boundary)) => {
            trade_refusal(ingress, event, &boundary, settings, true);
            return;
        }
        None | Some(Trade::NotApplicable) => {
            // Context-free OI has no producer binding; do not borrow an active epoch.
            if matches!(event, MarketEvent::OpenInterest(_)) {
                return;
            }
            mapper::map_accepted_event_with_open_interest_generation(event, settings, 1)
        }
    };
    if let Some(item) = item {
        ingress.record_observation_refusal(item.observation, settings);
    }
}

pub(super) fn direct(
    ingress: &ObservationIngress,
    observation: v2_market_observation::TypedObservation,
    settings: &SharedSettingsSnapshot,
) {
    if let Some(item) = mapper::direct_work_item(observation, settings) {
        ingress.record_observation_refusal(item.observation, settings);
    }
}

pub(super) fn mark(
    ingress: &ObservationIngress,
    event: &MarketEvent,
    context: Option<MarkPriceCompanion>,
    time: Option<SourceTimeEvidence>,
    settings: &SharedSettingsSnapshot,
) -> IngressOutcome {
    let Some(context) = context else {
        return IngressOutcome::Unavailable;
    };
    if physical_transport::mark(event, context, time, settings).is_none() {
        return IngressOutcome::Unavailable;
    }
    if let Some(mut item) =
        mapper::map_accepted_event_with_open_interest_generation(event, settings, 1)
    {
        item.observation.header.sample.source.source_generation = context.source_generation;
        ingress.record_observation_refusal(item.observation, settings);
    }
    IngressOutcome::Unavailable
}

pub(super) fn open_interest(
    ingress: &ObservationIngress,
    event: &MarketEvent,
    source: &crate::market_worker_open_interest::slot::CurrentOiSourceBinding,
    time: Option<SourceTimeEvidence>,
    settings: &SharedSettingsSnapshot,
) -> IngressOutcome {
    if !source.matches_settings(settings) || super::point_time::oi(event, time).is_none() {
        return IngressOutcome::Unavailable;
    }
    let MarketEvent::OpenInterest(sample) = event else {
        return IngressOutcome::Unavailable;
    };
    if let Some(observation) = super::open_interest_source::map_current_open_interest(
        sample,
        settings,
        source.generation(),
    ) {
        ingress.record_observation_refusal(observation, settings);
    }
    IngressOutcome::Unavailable
}

pub(super) fn liquidation(
    ingress: &ObservationIngress,
    event: &MarketEvent,
    value: v2_market_data_binance::liquidation::LiquidationCompanionDisposition,
    settings: &SharedSettingsSnapshot,
) -> IngressOutcome {
    if let Some(observation) = super::liquidation::map(event, value, settings) {
        ingress.record_observation_refusal(observation, settings);
    }
    IngressOutcome::Unavailable
}
