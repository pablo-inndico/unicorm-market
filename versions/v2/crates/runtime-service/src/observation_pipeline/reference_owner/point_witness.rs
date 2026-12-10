//! Post-cache-commit mark/index evidence. Cold and legacy raw facts carry no live proof.
use super::{ReferenceOwner, ReferenceOwnerError, ReferenceOwnerUpdate};
use crate::observation_pipeline::{
    ingress::point_currency::{PointCurrencyRead, PointRole},
    mapper::ObservationWorkItem,
    point_transport::AppliedPoint,
};
use std::sync::Arc;
use v2_market_observation::*;
use v2_runtime_core::SharedSettingsSnapshot;

#[derive(Clone, Debug)]
pub(in crate::observation_pipeline) struct ReferencePointWitness {
    settings: SharedSettingsSnapshot,
    mark: Option<(AdmittedReferenceFact<MarkPriceFact>, AppliedPoint)>,
    index: Option<(AdmittedReferenceFact<IndexPriceFact>, AppliedPoint)>,
}
impl ReferencePointWitness {
    pub fn new(settings: &SharedSettingsSnapshot) -> Self {
        Self {
            settings: settings.clone(),
            mark: None,
            index: None,
        }
    }
    fn committed(&mut self, item: &ObservationWorkItem, snapshot: &ReferenceObservationSnapshot) {
        if !matches!(
            item.observation.payload,
            ObservationPayload::ReferencePrice { .. }
        ) {
            return;
        }
        let sample = item.observation.header.sample;
        if let Some(mark) = snapshot
            .mark
            .filter(|m| m.fact.identity == sample && Some(m.admission) == snapshot.latest_admission)
        {
            self.mark = Some((mark, AppliedPoint::committed(item, mark.fact.price)));
        }
        if let Some(index) = snapshot
            .index
            .filter(|i| i.fact.identity == sample && Some(i.admission) == snapshot.latest_admission)
        {
            self.index = Some((index, AppliedPoint::committed(item, index.fact.price)));
        }
    }
    pub fn qualify(
        &self,
        snapshot: &ReferenceObservationSnapshot,
        read: Option<&PointCurrencyRead>,
        settings: &SharedSettingsSnapshot,
    ) -> (PointInputQuality, PointInputQuality, bool) {
        let selected_mark = snapshot.mark.map(|value| value.fact.identity);
        let selected_index = snapshot.index.map(|value| value.fact.identity);
        let mut mark = crate::observation_pipeline::point_time::selected(
            self.mark.as_ref().map(|(_, point)| point),
            selected_mark,
            PointRole::Mark,
            read,
            settings,
        );
        let mut index = crate::observation_pipeline::point_time::selected(
            self.index.as_ref().map(|(_, point)| point),
            selected_index,
            PointRole::Mark,
            read,
            settings,
        );
        let identity = snapshot.mark_index_premium.metric.identity;
        let contract = Arc::ptr_eq(&self.settings, settings)
            && snapshot.schema_version == REFERENCE_OBSERVATION_SNAPSHOT_SCHEMA_VERSION
            && snapshot.settings_revision == settings.revision()
            && snapshot.settings_fingerprint == settings.fingerprint()
            && identity.metric == MetricId::MarkIndexPremium
            && identity.formula == FormulaId::MarkIndexPremiumV1
            && identity.unit == v2_runtime_core::MeasurementUnit::BasisPoints
            && identity.window_us == settings.candidate().stale_after_us;
        let mark_exact = self.mark.as_ref().is_some_and(|(saved, point)| {
            snapshot.mark.is_some_and(|cached| {
                cached.admission == saved.admission
                    && cached.fact.identity == saved.fact.identity
                    && cached.fact.price.to_bits() == point.word
            })
        }) && snapshot.mark_index_premium.comparison_input == mark.input;
        let index_exact = self.index.as_ref().is_some_and(|(saved, point)| {
            snapshot.index.is_some_and(|cached| {
                cached.admission == saved.admission
                    && cached.fact.identity == saved.fact.identity
                    && cached.fact.price.to_bits() == point.word
            })
        }) && snapshot.mark_index_premium.reference_input == index.input;
        if !contract || (!mark_exact && self.mark.is_some() && selected_mark.is_some()) {
            mark = crate::observation_pipeline::point_time::refused(selected_mark);
        }
        if !contract || (!index_exact && self.index.is_some() && selected_index.is_some()) {
            index = crate::observation_pipeline::point_time::refused(selected_index);
        }
        let current =
            mark.state == PointCurrencyState::Current && index.state == PointCurrencyState::Current;
        (mark, index, current)
    }
}
impl ReferenceOwner {
    pub(in crate::observation_pipeline) fn apply_item(
        &mut self,
        item: &ObservationWorkItem,
        time: u64,
    ) -> Result<Option<ReferenceOwnerUpdate>, ReferenceOwnerError> {
        let update = self.apply(item.observation, time)?;
        if let Some(update) = &update {
            self.point_witness.committed(item, &update.snapshot);
        }
        Ok(update)
    }
    pub(in crate::observation_pipeline) fn point_witness(&self) -> &ReferencePointWitness {
        &self.point_witness
    }
}
#[cfg(test)]
#[path = "point_witness_spec.rs"]
mod spec;
