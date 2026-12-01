use std::sync::mpsc::TrySendError;

use super::gate::PublicationGate;
use super::{IngressOutcome, ObservationIngress, ObservationIngressLoss, binding::capture_binding};
use crate::observation_pipeline::mapper::ObservationWorkItem;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum AdmissionPhase {
    BeforeBinding,
    BeforeSend,
    #[cfg(test)]
    AfterSend,
    #[cfg(test)]
    AfterEnqueue,
}

impl ObservationIngress {
    pub(crate) fn record_scoped_trade_loss(
        &self,
        loss: ObservationIngressLoss,
        source: v2_market_observation::SourceIdentity,
        settings: &v2_runtime_core::SharedSettingsSnapshot,
    ) -> bool {
        use v2_market_observation::{ObservationFamily, SourceRoute, VenueId};
        if !std::sync::Arc::ptr_eq(settings, &self.settings)
            || loss.family != ObservationFamily::ExecutedTrade
            || source.venue != VenueId::Binance
            || source.route != SourceRoute::FuturesPublicTrade
            || source.settings_revision != self.settings.revision()
            || source.settings_fingerprint != self.settings.fingerprint()
            || source.pair.as_str() != self.settings.pair().as_str()
            || source.source_generation == 0
            || source.source_generation != loss.source_generation
            || !super::buffered_family(loss.family, settings)
        {
            return false;
        }
        let Some(key) = super::trade_currency::TradeNamespace::price_source(source) else {
            return false;
        };
        let Some(_lease) = self.gate.try_enter() else {
            return false;
        };
        let _writing = self.trade_currency.begin();
        _writing.lose(key, loss.source_generation);
        let binding = capture_binding(
            &self.settings,
            self.base_status.as_ref(),
            &self.capture_authority,
        );
        self.partitions[usize::from(loss.family.code() - 1)]
            .telemetry
            .lost_scoped_lineage(
                loss,
                binding,
                v2_market_dataset::ObservationLossSource::route_only(source),
            );
        true
    }
    pub(crate) fn try_publish(&self, item: ObservationWorkItem) -> IngressOutcome {
        self.publish_with_observer(item, |_| {})
    }

    #[cfg(test)]
    pub(crate) fn try_publish_observed(
        &self,
        item: ObservationWorkItem,
        observer: impl FnMut(AdmissionPhase),
    ) -> IngressOutcome {
        self.publish_with_observer(item, observer)
    }

    fn publish_with_observer(
        &self,
        mut item: ObservationWorkItem,
        mut observer: impl FnMut(AdmissionPhase),
    ) -> IngressOutcome {
        if !super::buffered_family(item.observation.header.family, &self.settings) {
            return IngressOutcome::Unavailable;
        }
        let Some(_lease) = self.gate.try_enter() else {
            return IngressOutcome::Unavailable;
        };
        observer(AdmissionPhase::BeforeBinding);
        let family = item.observation.header.family;
        if let Some(role) = super::point_currency::PointRole::for_family(family) {
            return self.publish_point(item, role, observer);
        }
        let partition = &self.partitions[usize::from(family.code() - 1)];
        debug_assert_eq!(partition.family, family);
        let generation = item.observation.header.sample.source.source_generation;
        let trade = if family == v2_market_observation::ObservationFamily::ExecutedTrade {
            let Some(key) = super::trade_currency::TradeNamespace::classify(item.observation)
            else {
                return IngressOutcome::Unavailable;
            };
            let source = item.observation.header.sample.source;
            if !std::sync::Arc::ptr_eq(&item.settings, &self.settings)
                || source.settings_revision != self.settings.revision()
                || source.settings_fingerprint != self.settings.fingerprint()
                || source.pair.as_str() != self.settings.candidate().pair().as_str()
                || !self.trade_currency.can_admit(key, generation)
            {
                return IngressOutcome::Unavailable;
            }
            Some(key)
        } else {
            if !partition.telemetry.admit_generation(generation) {
                return IngressOutcome::Unavailable;
            }
            None
        };
        item.capture_binding = capture_binding(
            &self.settings,
            self.base_status.as_ref(),
            &self.capture_authority,
        );
        observer(AdmissionPhase::BeforeSend);
        let writing = trade.map(|_| self.trade_currency.begin());
        let reserved_depth = partition.telemetry.reserve();
        match partition.sender.try_send(item) {
            Ok(()) => {
                #[cfg(test)]
                observer(AdmissionPhase::AfterEnqueue);
                if let Some(key) = trade {
                    writing
                        .as_ref()
                        .expect("trade write guard")
                        .commit(key, generation);
                    partition
                        .telemetry
                        .generation
                        .fetch_max(generation, std::sync::atomic::Ordering::Acquire);
                }
                drop(writing);
                #[cfg(test)]
                observer(AdmissionPhase::AfterSend);
                partition.telemetry.accepted(reserved_depth);
                IngressOutcome::Accepted
            }
            Err(TrySendError::Full(item)) => {
                partition.telemetry.rejected();
                if let Some(key) = trade {
                    writing
                        .as_ref()
                        .expect("trade write guard")
                        .lose(key, generation);
                }
                partition.telemetry.lost(family, &item);
                IngressOutcome::Full
            }
            Err(TrySendError::Disconnected(item)) => {
                partition.telemetry.rejected();
                if let Some(key) = trade {
                    writing
                        .as_ref()
                        .expect("trade write guard")
                        .lose(key, generation);
                }
                partition.telemetry.lost(family, &item);
                IngressOutcome::Disconnected
            }
        }
    }

    pub(crate) fn record_scoped_liquidation_loss(
        &self,
        loss: ObservationIngressLoss,
        source: v2_market_observation::SourceIdentity,
        settings: &v2_runtime_core::SharedSettingsSnapshot,
    ) -> bool {
        if loss.family != v2_market_observation::ObservationFamily::ForcedLiquidation
            || loss.source_generation != source.source_generation
            || !super::liquidation_loss::valid_origin(&self.settings, settings, source)
        {
            return false;
        }
        let observer = self.liquidation_loss();
        let mut accepted = false;
        self.record_loss_with_observer(loss, |phase| {
            if phase == AdmissionPhase::BeforeSend {
                accepted = true;
                if let Some(observer) = observer.as_ref() {
                    observer.observe(loss);
                }
            }
        });
        accepted
    }

    pub(crate) fn record_loss(&self, loss: ObservationIngressLoss) {
        self.record_loss_with_observer(loss, |_| {});
    }

    #[cfg(test)]
    pub(crate) fn record_loss_observed(
        &self,
        loss: ObservationIngressLoss,
        observer: impl FnMut(AdmissionPhase),
    ) {
        self.record_loss_with_observer(loss, observer);
    }

    fn record_loss_with_observer(
        &self,
        loss: ObservationIngressLoss,
        mut observer: impl FnMut(AdmissionPhase),
    ) {
        if !super::buffered_family(loss.family, &self.settings) {
            return;
        }
        let Some(_lease) = self.gate.try_enter() else {
            return;
        };
        observer(AdmissionPhase::BeforeBinding);
        if let Some(role) = super::point_currency::PointRole::for_family(loss.family) {
            self.record_point_loss(loss, role, observer);
            return;
        }
        let partition = &self.partitions[usize::from(loss.family.code() - 1)];
        debug_assert_eq!(partition.family, loss.family);
        let trade_loss = loss.family == v2_market_observation::ObservationFamily::ExecutedTrade;
        let writing = trade_loss.then(|| self.trade_currency.begin());
        if let Some(writing) = writing.as_ref() {
            writing.lose_unknown();
        }
        if trade_loss || partition.telemetry.admit_generation(loss.source_generation) {
            let binding = capture_binding(
                &self.settings,
                self.base_status.as_ref(),
                &self.capture_authority,
            );
            observer(AdmissionPhase::BeforeSend);
            partition.telemetry.lost_lineage(loss, binding);
        }
    }

    pub(crate) fn publication_gate(&self) -> PublicationGate {
        self.gate.clone()
    }

    pub(crate) fn close(&self) {
        self.gate.close();
    }

    pub(crate) fn is_closed(&self) -> bool {
        self.gate.is_closed()
    }

    /// Must be sampled before the owner subsequently checks the receiver.
    pub(crate) fn publishers_finished(&self) -> bool {
        self.gate.is_closed_and_idle()
    }

    #[cfg(test)]
    pub(crate) fn closure_observed_for_test(&self) -> bool {
        self.gate.closed_was_observed()
    }
}
