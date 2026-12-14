//! Captured mark identity at the existing post-canonical observation boundary.
use super::{
    ObservationPipeline,
    ingress::{IngressOutcome, ObservationIngress, ObservationIngressLoss},
};
use std::sync::Arc;
use v2_market_data_binance::{
    FuturesMarketFamily, FuturesStreamRoute, MarkPriceCompanion, MarkPriceFrame,
};
use v2_market_observation::ObservationFamily;
use v2_runtime_core::{MarketEvent, SharedSettingsSnapshot, SourceVenue};

/// Settings rebasing follows canonical acceptance; transport identity is untouched.
pub(crate) fn restamp(value: &mut Option<MarkPriceCompanion>, s: &SharedSettingsSnapshot) {
    if let Some(v) = value {
        v.source_revision = s.revision();
        v.source_fingerprint = s.fingerprint();
    }
}

pub(super) fn configured_origin(
    event: &MarketEvent,
    v: MarkPriceCompanion,
    s: &SharedSettingsSnapshot,
) -> bool {
    let pair = s.pair().as_str();
    let event_matches = match event {
        MarketEvent::MarkPrice(e) => e.symbol == pair,
        MarketEvent::ReferencePrice(e) => {
            e.source.venue == SourceVenue::FuturesPerpetual
                && e.source.instrument == pair
                && e.source.source_revision == s.revision()
                && e.source.source_fingerprint == s.fingerprint()
        }
        _ => false,
    };
    event_matches
        && v.market_family == FuturesMarketFamily::UsdM
        && v.route == FuturesStreamRoute::Market
        && v.pair.as_str() == pair
        && v.symbol.as_str() == pair
        && v.source_revision == s.revision()
        && v.source_fingerprint == s.fingerprint()
}

/// Refusals cannot fabricate lineage from an unassociated context. Existing ingress
/// owns all actual send/full/disconnect accounting, exactly once per mapped frame.
#[cfg(test)]
fn admit_to(
    ingress: &ObservationIngress,
    event: &MarketEvent,
    v: MarkPriceCompanion,
    s: &SharedSettingsSnapshot,
) -> IngressOutcome {
    admit_to_timed(
        ingress,
        event,
        v,
        Some(v2_market_data_binance::source_time::SourceTimeEvidence::unknown()),
        s,
    )
}
pub(super) fn admit_to_timed(
    ingress: &ObservationIngress,
    event: &MarketEvent,
    v: MarkPriceCompanion,
    time: Option<v2_market_data_binance::source_time::SourceTimeEvidence>,
    s: &SharedSettingsSnapshot,
) -> IngressOutcome {
    if !configured_origin(event, v, s)
        || v.source_generation == 0
        || v.frame.event_time_us > v.frame.receive_time_us
        || MarkPriceFrame::from_event(event) != Some(v.frame)
        || super::point_time::mark(v, time).is_none()
    {
        return IngressOutcome::Unavailable;
    }
    if let Some(origin) = super::physical_transport::mark(event, v, time, s)
        && !origin.observe(ingress)
    {
        return IngressOutcome::Unavailable;
    }
    if let Some(item) = super::point_transport::mark_item_with_time(ingress, event, v, time, s) {
        return ingress.try_publish(item);
    }
    ingress.record_loss(ObservationIngressLoss {
        family: ObservationFamily::ReferencePrice,
        source_generation: v.source_generation,
        provider_sequence: v.frame.provider_sequence,
        event_time_us: v.frame.event_time_us,
        receive_time_us: v.frame.receive_time_us,
    });
    IngressOutcome::Unavailable
}

impl ObservationPipeline {
    pub(crate) fn try_publish_accepted_mark(
        &self,
        event: &MarketEvent,
        context: Option<MarkPriceCompanion>,
        time: Option<v2_market_data_binance::source_time::SourceTimeEvidence>,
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
        if !Arc::ptr_eq(&plan.settings, s) {
            return super::refusals::mark(&active.ingress, event, context, time, s);
        }
        let Some(context) = context else {
            return IngressOutcome::Unavailable;
        };
        if let Some(origin) = super::physical_transport::mark(event, context, time, s)
            && !origin.observe(&active.ingress)
        {
            return IngressOutcome::Unavailable;
        }
        if !s.candidate().observation_policy.reference_price_bridge {
            return IngressOutcome::Unavailable;
        }
        admit_to_timed(&active.ingress, event, context, time, s)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use v2_market_data_binance::AdapterPairIdentity;
    use v2_runtime_core::{MarkPriceEvent, SettingsCandidate, SettingsPort};

    #[test]
    fn noncausal_associated_frame_never_delivers_or_records_known_loss() {
        let mut candidate = SettingsCandidate::minimal("BTCUSDT");
        candidate.dataset_policy.enabled = false;
        candidate.observation_policy.companion_recording_enabled = false;
        candidate.observation_policy.reference_price_bridge = true;
        let s = SettingsPort::new().apply(candidate).unwrap();
        let event = MarketEvent::MarkPrice(MarkPriceEvent {
            symbol: "BTCUSDT".into(),
            mark_price: 100.0,
            exchange_time_us: 100,
            received_time_us: 99,
        });
        let value = MarkPriceCompanion {
            market_family: FuturesMarketFamily::UsdM,
            route: FuturesStreamRoute::Market,
            symbol: AdapterPairIdentity::new("BTCUSDT").unwrap(),
            pair: AdapterPairIdentity::new("BTCUSDT").unwrap(),
            source_generation: 7,
            source_revision: s.revision(),
            source_fingerprint: s.fingerprint(),
            frame: MarkPriceFrame::from_event(&event).unwrap(),
        };
        let (ingress, mut receiver) = ObservationIngress::bounded(s.clone());
        let before = *ingress
            .snapshot()
            .family(ObservationFamily::ReferencePrice)
            .unwrap();
        // Deliberately exercise the post-canonical helper's defensive boundary.
        assert_eq!(
            admit_to(&ingress, &event, value, &s),
            IngressOutcome::Unavailable
        );
        let after = *ingress
            .snapshot()
            .family(ObservationFamily::ReferencePrice)
            .unwrap();
        assert_eq!(
            after.drops, before.drops,
            "contradictory clocks became known loss lineage"
        );
        assert_eq!(after.loss_boundaries, before.loss_boundaries);
        assert_eq!(after.generation, before.generation);
        assert_eq!(after.high_water, before.high_water);
        assert!(receiver.try_next().is_none());
    }

    #[test]
    fn valid_handoff_is_allocation_free_and_accounts_full_and_disconnected_once() {
        let mut candidate = SettingsCandidate::minimal("BTCUSDT");
        candidate.dataset_policy.enabled = false;
        candidate.observation_policy.companion_recording_enabled = false;
        candidate.observation_policy.reference_price_bridge = true;
        let s = SettingsPort::new().apply(candidate).unwrap();
        let event = MarketEvent::MarkPrice(MarkPriceEvent {
            symbol: "BTCUSDT".into(),
            mark_price: 100.0,
            exchange_time_us: 100,
            received_time_us: 101,
        });
        let value = MarkPriceCompanion {
            market_family: FuturesMarketFamily::UsdM,
            route: FuturesStreamRoute::Market,
            symbol: AdapterPairIdentity::new("BTCUSDT").unwrap(),
            pair: AdapterPairIdentity::new("BTCUSDT").unwrap(),
            source_generation: 7,
            source_revision: s.revision(),
            source_fingerprint: s.fingerprint(),
            frame: MarkPriceFrame::from_event(&event).unwrap(),
        };
        let (ingress, mut receiver) = ObservationIngress::bounded(s.clone());
        let (outcome, allocations) =
            crate::observation_pipeline_spec::count_local_handoff_allocations(|| {
                admit_to(&ingress, &event, value, &s)
            });
        assert_eq!(outcome, IngressOutcome::Accepted);
        assert_eq!(
            allocations, 0,
            "fixed context validation plus actual bounded handoff"
        );
        let item = receiver.try_next().unwrap();
        assert!(Arc::ptr_eq(&item.settings, &s));
        assert_eq!(item.observation.header.sample.source.source_generation, 7);
        assert_eq!(
            item.observation.header.sample.provider_sequence,
            value.frame.provider_sequence
        );
        assert_eq!(
            item.observation.header.sample.event_time_us,
            value.frame.event_time_us
        );
        assert_eq!(
            item.observation.header.sample.receive_time_us,
            value.frame.receive_time_us
        );
        drop(item);
        let capacity = ingress
            .snapshot()
            .family(ObservationFamily::ReferencePrice)
            .unwrap()
            .capacity;
        for _ in 0..capacity {
            assert_eq!(
                admit_to(&ingress, &event, value, &s),
                IngressOutcome::Accepted
            );
        }
        assert_eq!(admit_to(&ingress, &event, value, &s), IngressOutcome::Full);
        assert_eq!(
            ingress
                .snapshot()
                .family(ObservationFamily::ReferencePrice)
                .unwrap()
                .drops,
            1
        );
        let losses = ingress.take_losses();
        assert_eq!(losses.len(), 1);
        assert_eq!(
            (
                losses[0].source_generation,
                losses[0].provider_sequence,
                losses[0].event_time_us,
                losses[0].receive_time_us
            ),
            (7, 100, 100, 101)
        );
        for _ in 0..capacity {
            assert!(receiver.try_next().is_some());
        }
        assert!(receiver.try_next().is_none());
        drop(receiver);
        assert_eq!(
            admit_to(&ingress, &event, value, &s),
            IngressOutcome::Disconnected
        );
        assert_eq!(
            ingress
                .snapshot()
                .family(ObservationFamily::ReferencePrice)
                .unwrap()
                .drops,
            2
        );
        let losses = ingress.take_losses();
        assert_eq!(losses.len(), 1);
        assert_eq!(
            (
                losses[0].source_generation,
                losses[0].event_time_us,
                losses[0].receive_time_us
            ),
            (7, 100, 101)
        );
    }
}
