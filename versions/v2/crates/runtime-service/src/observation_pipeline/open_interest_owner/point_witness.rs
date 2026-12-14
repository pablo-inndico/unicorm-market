//! Applied OI data and independently applied mark evidence; never serialized authority.
use crate::observation_pipeline::{
    ingress::point_currency::{PointCurrencyRead, PointRole},
    mapper::ObservationWorkItem,
    point_transport::AppliedPoint,
};
use std::sync::Arc;
use v2_market_observation::*;
use v2_runtime_core::{MeasurementUnit, SharedSettingsSnapshot};

#[derive(Clone, Debug)]
pub(in crate::observation_pipeline) struct OpenInterestPointWitness {
    settings: SharedSettingsSnapshot,
    current: Option<(CurrentOpenInterestView, AppliedPoint)>,
    previous: Option<AppliedPoint>,
    mark: Option<AppliedPoint>,
    quality_floor: Option<(u64, u64)>,
    quality_blocked: bool,
    relative_word: Option<u64>,
    marked_word: Option<u64>,
}
impl OpenInterestPointWitness {
    pub fn new(settings: &SharedSettingsSnapshot) -> Self {
        Self {
            settings: settings.clone(),
            current: None,
            previous: None,
            mark: None,
            quality_floor: None,
            quality_blocked: false,
            relative_word: None,
            marked_word: None,
        }
    }
    pub fn oi_committed(
        &mut self,
        item: &ObservationWorkItem,
        snapshot: &OpenInterestObservationSnapshot,
    ) {
        let Some(current) = snapshot
            .current
            .filter(|c| c.identity == item.observation.header.sample)
        else {
            return;
        };
        self.previous = self.current.take().map(|(_, p)| p);
        self.current = Some((
            current,
            AppliedPoint::committed(item, current.open_interest_base),
        ));
        self.relative_word = snapshot.relative_change.value.map(f64::to_bits);
        self.marked_word = snapshot.marked_quote_amount.value.map(f64::to_bits);
    }
    pub fn mark_committed(
        &mut self,
        item: &ObservationWorkItem,
        snapshot: &OpenInterestObservationSnapshot,
    ) {
        if let ObservationPayload::ReferencePrice { mark_price, .. } = item.observation.payload {
            self.mark = Some(AppliedPoint::committed(item, mark_price));
            self.marked_word = snapshot.marked_quote_amount.value.map(f64::to_bits);
        }
    }
    pub fn accepts_quality(&mut self, item: &ObservationWorkItem) -> bool {
        if !Arc::ptr_eq(&item.settings, &self.settings) {
            return false;
        }
        let generation = item.observation.header.sample.source.source_generation;
        if item.point.is_unbound() {
            return self
                .current
                .as_ref()
                .is_none_or(|(_, p)| p.context.is_unbound());
        }
        let sample = item.observation.header.sample;
        let valid = item.point.matches_item(item)
            && item.point.provenance().producer == PointProducerKind::CurrentOpenInterestQuality
            && item.point.live_quality_current(generation, &self.settings)
            && self
                .quality_floor
                .is_none_or(|old| (generation, sample.provider_sequence) > old);
        if valid {
            self.quality_floor = Some((generation, sample.provider_sequence));
            if let ObservationPayload::OpenInterestSourceQuality(value) = item.observation.payload {
                self.quality_blocked = blocks_quality(value.availability, value.backoff_us);
            }
        }
        valid
    }
    pub fn allows_status(
        &self,
        record: &crate::observation_pipeline::open_interest_source::current_status::CurrentOiStatus,
    ) -> bool {
        if !record.valid_for(&self.settings) {
            return false;
        }
        match record.source.as_ref() {
            Some(source) => {
                record.ordinal.is_some_and(|ordinal| {
                    self.quality_floor
                        .is_none_or(|old| (source.generation(), ordinal) > old)
                }) && self.current.as_ref().is_some_and(|(_, p)| {
                    p.context
                        .live_quality_current(source.generation(), &self.settings)
                })
            }
            None => self
                .current
                .as_ref()
                .is_none_or(|(_, p)| p.context.is_unbound()),
        }
    }
    pub fn status_applied(
        &mut self,
        record: &crate::observation_pipeline::open_interest_source::current_status::CurrentOiStatus,
    ) {
        if let (Some(source), Some(ordinal)) = (&record.source, record.ordinal) {
            self.quality_floor = Some((source.generation(), ordinal));
            self.quality_blocked = record.status.unavailable_reason.is_some()
                || record.status.samples == 0
                || record.status.backoff_us > 0;
        }
    }
    pub fn quality_blocked(&self) -> bool {
        self.quality_blocked
    }
    pub fn qualify(
        &self,
        snapshot: &OpenInterestObservationSnapshot,
        read: Option<&PointCurrencyRead>,
        settings: &SharedSettingsSnapshot,
    ) -> (
        PointInputQuality,
        PointInputQuality,
        bool,
        bool,
        PointInputQuality,
    ) {
        let selected_current = snapshot.current.map(|value| value.identity);
        let selected_previous = snapshot.relative_inputs.and_then(|value| value.previous);
        let selected_mark = snapshot.marked_inputs.and_then(|value| value.mark);
        let mut current = super::super::point_time::selected(
            self.current.as_ref().map(|(_, point)| point),
            selected_current,
            PointRole::Oi,
            read,
            settings,
        );
        let mut previous = super::super::point_time::selected(
            self.previous.as_ref(),
            selected_previous,
            PointRole::Oi,
            read,
            settings,
        );
        let mut mark = super::super::point_time::selected(
            self.mark.as_ref(),
            selected_mark,
            PointRole::Mark,
            read,
            settings,
        );
        let exact = self.current.as_ref().is_some_and(|(saved, p)| {
            snapshot.current.is_some_and(|cached| {
                cached == *saved && cached.open_interest_base.to_bits() == p.word
            })
        });
        let contract = Arc::ptr_eq(&self.settings, settings) && snapshot.schema_version == 1;
        if !contract || (!exact && self.current.is_some() && selected_current.is_some()) {
            current = super::super::point_time::refused(selected_current);
        }
        if !contract {
            previous = super::super::point_time::refused(selected_previous);
            mark = super::super::point_time::refused(selected_mark);
        }
        let relative = snapshot.relative_inputs.is_some_and(|i| {
            Some(i.current) == current.input && i.previous == previous.input && i.mark.is_none()
        }) && current.state == PointCurrencyState::Current
            && previous.state == PointCurrencyState::Current
            && metric_contract(
                &snapshot.relative_change,
                MetricId::OpenInterestChange,
                FormulaId::OpenInterestChangeV1,
                MeasurementUnit::Ratio,
                settings,
            )
            && snapshot.relative_change.value.map(f64::to_bits) == self.relative_word;
        let marked = snapshot.marked_inputs.is_some_and(|i| {
            Some(i.current) == current.input && i.mark == mark.input && i.previous.is_none()
        }) && current.state == PointCurrencyState::Current
            && mark.state == PointCurrencyState::Current
            && metric_contract(
                &snapshot.marked_quote_amount,
                MetricId::OpenInterestMarkedQuoteAmount,
                FormulaId::OpenInterestMarkedQuoteAmountV1,
                MeasurementUnit::QuoteAmount,
                settings,
            )
            && snapshot.marked_quote_amount.value.map(f64::to_bits) == self.marked_word;
        (
            current,
            previous,
            contract && relative && !self.quality_blocked,
            contract && marked && !self.quality_blocked,
            mark,
        )
    }
}
fn blocks_quality(availability: ObservationAvailability, backoff: u64) -> bool {
    matches!(
        availability,
        ObservationAvailability::Unavailable
            | ObservationAvailability::Warming
            | ObservationAvailability::Stale
    ) || backoff > 0
}
fn metric_contract(
    metric: &MetricSnapshot,
    id: MetricId,
    formula: FormulaId,
    unit: MeasurementUnit,
    settings: &SharedSettingsSnapshot,
) -> bool {
    metric.identity.metric == id
        && metric.identity.formula == formula
        && metric.identity.unit == unit
        && metric.identity.window_us == settings.candidate().open_interest_poll_us
}
impl super::OpenInterestOwner {
    pub(in crate::observation_pipeline) fn point_witness(&self) -> &OpenInterestPointWitness {
        &self.point_witness
    }
}
#[cfg(test)]
#[path = "point_witness_spec.rs"]
mod spec;
