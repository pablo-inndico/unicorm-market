//! Exact extracted applied witness; no producer or formula policy belongs here.
use super::{
    ObservationWorkItem, PointContext, PointProducerKind, PointRole, SharedSettingsSnapshot,
};
use std::sync::Arc;
/// Actual applied point, carrying the immutable local binding and exact selected word.
#[derive(Clone, Debug)]
pub(in crate::observation_pipeline) struct AppliedPoint {
    pub sample: v2_market_observation::ProviderSampleIdentity,
    pub word: u64,
    pub context: PointContext,
}
impl AppliedPoint {
    pub fn committed(item: &ObservationWorkItem, value: f64) -> Self {
        Self {
            sample: item.observation.header.sample,
            word: value.to_bits(),
            context: if item.point.valid_applied_item(
                item,
                match item.observation.payload {
                    v2_market_observation::ObservationPayload::ReferencePrice { .. } => {
                        PointProducerKind::StreamingMark
                    }
                    v2_market_observation::ObservationPayload::CurrentOpenInterest { .. } => {
                        PointProducerKind::CurrentOpenInterest
                    }
                    _ => PointProducerKind::Unbound,
                },
            ) {
                item.point.clone()
            } else {
                PointContext::default()
            },
        }
    }
    pub fn quality(
        &self,
        role: PointRole,
        read: Option<&crate::observation_pipeline::ingress::point_currency::PointCurrencyRead>,
        settings: &SharedSettingsSnapshot,
    ) -> v2_market_observation::PointInputQuality {
        use v2_market_observation::{PointCurrencyState as State, PointInputQuality};
        let provenance = self.context.provenance();
        let mut quality = PointInputQuality {
            input: Some(self.sample),
            producer: provenance.producer,
            applied_gap_revision: provenance.gap_revision,
            applied_scope_gap_revision: provenance.scope_gap_revision,
            time_basis: provenance.time_basis,
            ..Default::default()
        };
        let Some(read) = read else {
            quality.state = State::ControlUnavailable;
            return quality;
        };
        if !self.context.matches_read(read) {
            quality.state = State::ForeignScope;
            return quality;
        }
        let Some(scope) = read.scope.upgrade() else {
            quality.state = State::ControlUnavailable;
            return quality;
        };
        if !Arc::ptr_eq(scope.settings(), settings) {
            quality.state = State::ForeignScope;
            return quality;
        }
        let Some(row) = read.role(role) else {
            quality.state = State::ControlUnavailable;
            return quality;
        };
        quality.known_epoch = Some(row.known_epoch);
        quality.admitted_epoch = Some(row.admitted_epoch);
        quality.current_gap_revision = Some(row.gap_revision);
        quality.current_scope_gap_revision = row.scope_gap_revision;
        quality.gap_receive_time_us =
            (row.gap_receive_time_us > 0).then_some(row.gap_receive_time_us);
        quality.unclocked_gap_detection_us =
            (row.unclocked_gap_detection_us > 0).then_some(row.unclocked_gap_detection_us);
        let physical = role == PointRole::Mark
            && matches!(
                provenance.time_basis,
                v2_market_observation::PointTimeBasis::Provider
                    | v2_market_observation::PointTimeBasis::ReceiveFallback
            );
        quality.state = if physical && read.market_epoch.is_none() {
            State::ControlUnavailable
        } else if physical
            && read
                .market_epoch
                .is_some_and(|epoch| epoch > 0 && epoch != self.sample.source.source_generation)
        {
            State::EpochChanged
        } else if row.exhausted {
            State::Exhausted
        } else if self.sample.source.source_generation != row.known_epoch
            || self.sample.source.source_generation != row.admitted_epoch
        {
            State::EpochChanged
        } else if row.scope_gap_revision.is_none() {
            State::ControlUnavailable
        } else if provenance.scope_gap_revision != row.scope_gap_revision {
            State::AdmissionGap
        } else if self.sample.receive_time_us
            <= row.gap_receive_time_us.max(row.unclocked_gap_detection_us)
        {
            State::BeforeGapBoundary
        } else {
            State::Current
        };
        quality
    }
}
