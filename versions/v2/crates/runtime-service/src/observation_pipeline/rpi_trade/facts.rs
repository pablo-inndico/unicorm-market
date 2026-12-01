//! Latest committed provider inputs, independently from the RPI window witness.
use crate::observation_pipeline::{
    ingress::{ObservationIngressSnapshot, trade_currency::TradeNamespace},
    mapper::ObservationWorkItem,
};
use std::sync::Arc;
use v2_market_observation::*;
use v2_runtime_core::SharedSettingsSnapshot;

pub(in crate::observation_pipeline) struct TradeFacts {
    settings: SharedSettingsSnapshot,
    rows: [Option<ProviderTradeFact>; MAX_PUBLIC_TRADE_INPUTS],
}
impl TradeFacts {
    pub fn new(settings: &SharedSettingsSnapshot) -> Self {
        Self {
            settings: settings.clone(),
            rows: [None; MAX_PUBLIC_TRADE_INPUTS],
        }
    }
    /// Call only after the ordinary actor accepts the input's owned family state.
    pub fn commit(&mut self, item: &ObservationWorkItem) -> bool {
        let source = item.observation.header.sample.source;
        if !Arc::ptr_eq(&item.settings, &self.settings)
            || source.settings_revision != self.settings.revision()
            || source.settings_fingerprint != self.settings.fingerprint()
            || source.pair.as_str() != self.settings.pair().as_str()
        {
            return false;
        }
        let Some(key) = TradeNamespace::classify(item.observation) else {
            return false;
        };
        let Ok(fact) = ProviderTradeFact::try_from(item.observation) else {
            return false;
        };
        if self.rows[key.slot()].is_some_and(|old| {
            old.observation().header.sample.source.source_generation > source.source_generation
        }) {
            return false;
        }
        self.rows[key.slot()] = Some(fact);
        true
    }
    pub fn snapshot(
        &self,
        ingress: &ObservationIngressSnapshot,
        now_us: u64,
    ) -> PublicTradeSnapshot {
        let inputs = self
            .rows
            .iter()
            .flatten()
            .map(|fact| {
                let raw = *fact.observation();
                let (currency, admitted_epoch, lost_epoch, known_transport_epoch) =
                    ingress.trade_currency.map_or(
                        (PointCurrencyState::ControlUnavailable, None, None, None),
                        |read| read.fact_currency(raw),
                    );
                let age_us = (raw.header.sample.receive_time_us > 0)
                    .then(|| now_us.checked_sub(raw.header.sample.receive_time_us))
                    .flatten();
                let mut limitations = raw.header.limitations;
                if matches!(raw.payload, ObservationPayload::ExecutedTradeRpi { .. }) {
                    limitations.insert(LimitationCode::ProviderAggregatedExecution);
                }
                let mut availability = if limitations.is_empty() {
                    ObservationAvailability::Authoritative
                } else {
                    ObservationAvailability::Partial
                };
                if currency != PointCurrencyState::Current {
                    availability = ObservationAvailability::Unavailable;
                    limitations.insert(LimitationCode::SourceUnavailable);
                }
                match age_us {
                    None => {
                        availability = ObservationAvailability::Unavailable;
                        limitations.insert(LimitationCode::InvalidProviderValue);
                    }
                    Some(age) if age > self.settings.candidate().stale_after_us => {
                        if availability != ObservationAvailability::Unavailable {
                            availability = ObservationAvailability::Stale;
                        }
                        limitations.insert(LimitationCode::StaleInput);
                    }
                    Some(_) => {}
                }
                if fact.quantity_unit() == TradeQuantityUnit::ProviderUnverified {
                    availability = ObservationAvailability::Unavailable;
                    limitations.insert(LimitationCode::ProviderUnitNotExplicit);
                    limitations.insert(LimitationCode::DatasetOnly);
                }
                PublicTradeInput {
                    fact: *fact,
                    quality: PublicTradeQuality {
                        data_class: DataClass::QualityMetadata,
                        availability,
                        currency,
                        admitted_epoch,
                        lost_epoch,
                        known_transport_epoch,
                        age_us,
                        time_basis: PointTimeBasis::Unknown,
                        limitations,
                    },
                }
            })
            .collect::<Vec<_>>()
            .into_boxed_slice();
        PublicTradeSnapshot {
            schema_version: 1,
            inputs,
        }
    }
}
#[cfg(test)]
#[path = "facts_spec.rs"]
mod spec;
