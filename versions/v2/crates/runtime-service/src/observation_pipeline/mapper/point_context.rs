//! Private immutable binding. Portable provenance cannot construct live evidence.
use super::ObservationWorkItem;
use crate::observation_pipeline::{
    ingress::point_currency::{PointCurrency, PointCurrencyRead, PointRole},
    point_transport::VerifiedPointProducer,
};
use std::sync::{Arc, Weak};
use v2_market_observation::{
    ObservationHeader, ObservationPayload, OpenInterestSourceQuality, PointInputProvenance,
    PointProducerKind,
};
#[derive(Clone, Debug, Default)]
pub(crate) struct PointContext {
    scope: Weak<PointCurrency>,
    provenance: PointInputProvenance,
    seal: PointSeal,
}
#[derive(Clone, Debug, Default)]
enum PointSeal {
    #[default]
    None,
    Data(ObservationHeader, [Option<u64>; 6]),
    Quality(OpenInterestSourceQuality),
}
impl PointContext {
    /// Portable evidence only; never exports the live scope or binding seal.
    pub(in crate::observation_pipeline) fn recorded_provenance(
        &self,
        item: &ObservationWorkItem,
    ) -> Option<PointInputProvenance> {
        self.valid_applied_item(item, self.provenance.producer)
            .then_some(self.provenance)
    }
    pub(in crate::observation_pipeline) fn bind_once(
        scope: &Arc<PointCurrency>,
        item: &ObservationWorkItem,
        producer: VerifiedPointProducer<'_>,
    ) -> Option<Self> {
        if !item.point.is_unbound() || !producer.matches(item, scope.settings()) {
            return None;
        }
        let kind = producer.kind();
        let (gap_revision, scope_gap_revision) = if matches!(
            kind,
            PointProducerKind::StreamingMark | PointProducerKind::CurrentOpenInterest
        ) {
            let (lifetime, relevant) = scope.capture_scoped_gap(
                producer.role(),
                item.observation.header.sample.source.source_generation,
            )?;
            (Some(lifetime), Some(relevant))
        } else {
            (None, None)
        };
        Some(Self {
            scope: Arc::downgrade(scope),
            provenance: PointInputProvenance {
                producer: kind,
                gap_revision,
                scope_gap_revision,
                time_basis: producer.time_basis(),
            },
            seal: match item.observation.payload {
                ObservationPayload::OpenInterestSourceQuality(value) => PointSeal::Quality(value),
                payload => PointSeal::Data(item.observation.header, payload_words(payload)),
            },
        })
    }
    pub(in crate::observation_pipeline) fn matches_item(&self, item: &ObservationWorkItem) -> bool {
        if self.is_unbound() {
            return false;
        }
        match (&self.seal, item.observation.payload) {
            (PointSeal::Data(header, words), payload) => {
                *header == item.observation.header && *words == payload_words(payload)
            }
            (PointSeal::Quality(saved), ObservationPayload::OpenInterestSourceQuality(value)) => {
                *saved == value
                    && value.is_semantically_valid()
                    && item.observation.header.schema_version
                        == v2_market_observation::OBSERVATION_SCHEMA_VERSION
                    && item.observation.header.data_class
                        == v2_market_observation::DataClass::QualityMetadata
                    && item.observation.header.sample == value.identity
                    && item.observation.header.family == value.family
                    && item.observation.header.limitations == value.limitations
            }
            _ => false,
        }
    }
    pub(in crate::observation_pipeline) fn valid_applied_item(
        &self,
        item: &ObservationWorkItem,
        kind: PointProducerKind,
    ) -> bool {
        self.provenance.producer == kind
            && self.matches_item(item)
            && self
                .scope
                .upgrade()
                .is_some_and(|s| Arc::ptr_eq(s.settings(), &item.settings))
    }
    pub(in crate::observation_pipeline) fn live_quality_current(
        &self,
        generation: u64,
        settings: &v2_runtime_core::SharedSettingsSnapshot,
    ) -> bool {
        self.scope.upgrade().is_some_and(|s| {
            Arc::ptr_eq(s.settings(), settings) && s.known_epoch(PointRole::Oi) == generation
        })
    }
    pub(crate) fn is_unbound(&self) -> bool {
        self.provenance.producer == PointProducerKind::Unbound
    }
    pub(in crate::observation_pipeline) fn belongs_to(&self, scope: &Arc<PointCurrency>) -> bool {
        !self.is_unbound() && self.scope.as_ptr() == Arc::as_ptr(scope)
    }
    pub(in crate::observation_pipeline) fn matches_read(&self, read: &PointCurrencyRead) -> bool {
        !self.is_unbound() && Weak::ptr_eq(&self.scope, &read.scope)
    }
    pub(in crate::observation_pipeline) fn provenance(&self) -> PointInputProvenance {
        self.provenance
    }
}
#[cfg(test)]
#[path = "point_context/recording_spec.rs"]
mod recording_spec;
fn payload_words(payload: ObservationPayload) -> [Option<u64>; 6] {
    match payload {
        ObservationPayload::ReferencePrice {
            mark_price,
            index_price,
            estimated_settle_price,
            funding_rate,
            next_funding_time_us,
        } => [
            Some(mark_price.to_bits()),
            index_price.map(f64::to_bits),
            estimated_settle_price.map(f64::to_bits),
            funding_rate.map(f64::to_bits),
            next_funding_time_us,
            None,
        ],
        ObservationPayload::CurrentOpenInterest {
            open_interest_base,
            requested_cadence_us,
            observed_cadence_us,
            rate_limited,
        } => [
            Some(open_interest_base.to_bits()),
            Some(requested_cadence_us),
            observed_cadence_us,
            Some(u64::from(rate_limited)),
            None,
            None,
        ],
        _ => [None; 6],
    }
}
