//! Bounded point delivery. Attempt, successful enqueue and applied data are separate.
use super::{
    IngressOutcome, ObservationIngress, ObservationIngressLoss, admission::AdmissionPhase,
    binding::capture_binding, point_currency::PointRole,
};
use crate::observation_pipeline::mapper::ObservationWorkItem;
use std::sync::{Arc, atomic::Ordering, mpsc::TrySendError};
use v2_market_observation::{
    MarketFamily, OBSERVATION_SCHEMA_VERSION, PointProducerKind, SourceRoute, VenueId,
};

impl ObservationIngress {
    pub(super) fn publish_point(
        &self,
        mut item: ObservationWorkItem,
        role: PointRole,
        mut observer: impl FnMut(AdmissionPhase),
    ) -> IngressOutcome {
        let header = item.observation.header;
        let source = header.sample.source;
        if !Arc::ptr_eq(&item.settings, &self.settings)
            || header.schema_version != OBSERVATION_SCHEMA_VERSION
            || header.family != item.observation.payload.family()
            || header.data_class != item.observation.payload.data_class()
            || source.settings_revision != self.settings.revision()
            || source.settings_fingerprint != self.settings.fingerprint()
            || source.pair.as_str() != self.settings.pair().as_str()
            || source.source_generation == 0
        {
            return IngressOutcome::Unavailable;
        }
        let bound = !item.point.is_unbound();
        let physical_floor = if role == PointRole::Mark {
            self.trade_currency
                .market
                .known(MarketFamily::UsdM)
                .unwrap_or(0)
        } else {
            0
        };
        if bound
            && (!item.point.matches_item(&item)
                || !item.point.belongs_to(&self.point_currency)
                || source.venue != VenueId::Binance
                || source.market_family != MarketFamily::UsdM
                || source.route
                    != match role {
                        PointRole::Mark => SourceRoute::MarkPrice,
                        PointRole::Oi => SourceRoute::CurrentOpenInterest,
                    }
                || source.source_generation < self.point_currency.known_epoch(role))
        {
            return IngressOutcome::Unavailable;
        }
        if bound
            && role == PointRole::Mark
            && physical_floor > 0
            && matches!(
                item.point.provenance().time_basis,
                v2_market_observation::PointTimeBasis::Provider
                    | v2_market_observation::PointTimeBasis::ReceiveFallback
            )
            && source.source_generation != physical_floor
        {
            return IngressOutcome::Unavailable;
        }
        let partition = &self.partitions[usize::from(header.family.code() - 1)];
        item.capture_binding = capture_binding(
            &self.settings,
            self.base_status.as_ref(),
            &self.capture_authority,
        );
        let write = self.point_currency.begin(role);
        if bound {
            write.observe_epoch(source.source_generation);
        }
        observer(AdmissionPhase::BeforeSend);
        let reserved = partition.telemetry.reserve();
        let data = matches!(
            item.point.provenance().producer,
            PointProducerKind::StreamingMark | PointProducerKind::CurrentOpenInterest
        );
        match partition.sender.try_send(item) {
            Ok(()) => {
                #[cfg(test)]
                observer(AdmissionPhase::AfterEnqueue);
                if data {
                    write.commit_data(source.source_generation);
                }
                partition
                    .telemetry
                    .generation
                    .fetch_max(source.source_generation, Ordering::Acquire);
                partition.telemetry.accepted(reserved);
                drop(write);
                #[cfg(test)]
                observer(AdmissionPhase::AfterSend);
                IngressOutcome::Accepted
            }
            Err(error) => {
                partition.telemetry.rejected();
                write.record_gap_for_epoch(
                    source.source_generation,
                    header.sample.receive_time_us,
                    crate::now_us(),
                    physical_floor,
                );
                let (item, outcome) = match error {
                    TrySendError::Full(item) => (item, IngressOutcome::Full),
                    TrySendError::Disconnected(item) => (item, IngressOutcome::Disconnected),
                };
                partition.telemetry.lost(header.family, &item);
                outcome
            }
        }
    }
    pub(super) fn record_point_loss(
        &self,
        loss: ObservationIngressLoss,
        role: PointRole,
        mut observer: impl FnMut(AdmissionPhase),
    ) {
        let write = self.point_currency.begin(role);
        let physical_floor = if role == PointRole::Mark {
            self.trade_currency
                .market
                .known(MarketFamily::UsdM)
                .unwrap_or(0)
        } else {
            0
        };
        write.record_gap_for_epoch(
            loss.source_generation,
            loss.receive_time_us,
            crate::now_us(),
            physical_floor,
        );
        let binding = capture_binding(
            &self.settings,
            self.base_status.as_ref(),
            &self.capture_authority,
        );
        observer(AdmissionPhase::BeforeSend);
        self.partitions[usize::from(loss.family.code() - 1)]
            .telemetry
            .lost_lineage(loss, binding);
    }
}
#[cfg(test)]
#[path = "point_admission_spec.rs"]
mod spec;
