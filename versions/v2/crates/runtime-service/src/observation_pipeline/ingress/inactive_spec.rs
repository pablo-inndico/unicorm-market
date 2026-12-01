use super::*;
use crate::observation_pipeline::open_interest_audit::CaptureBinding;
use v2_market_observation::{
    DataClass, IdentityProvenance, MarketFamily, Observation, ObservationHeader,
    ObservationPayload, PairIdentity, ProviderSampleIdentity, SourceIdentity, SourceRoute,
    TradeSide, VenueId,
};
use v2_runtime_core::{SettingsCandidate, SettingsPort};

fn settings(enabled: bool, capacity: usize) -> SharedSettingsSnapshot {
    let mut candidate = SettingsCandidate::minimal("BTCUSDT");
    candidate.observation_policy.executed_trade_bridge = enabled;
    candidate.observation_policy.high_rate_queue_capacity = capacity;
    candidate.observation_policy.sampled_queue_capacity = 2;
    SettingsPort::new().apply(candidate).unwrap()
}

fn item(
    settings: &SharedSettingsSnapshot,
    family: ObservationFamily,
    sequence: u64,
) -> ObservationWorkItem {
    let reserved = family == ObservationFamily::DerivedMetric;
    let source = SourceIdentity::new(
        VenueId::Binance,
        MarketFamily::UsdM,
        PairIdentity::new("BTCUSDT").unwrap(),
        if reserved {
            SourceRoute::ProviderBasis
        } else {
            SourceRoute::FuturesPublicTrade
        },
        IdentityProvenance::PayloadVerified,
        1,
        settings.revision(),
        settings.fingerprint(),
    );
    let payload = if reserved {
        ObservationPayload::ReferencePrice {
            mark_price: 100.0,
            index_price: Some(99.9),
            estimated_settle_price: None,
            funding_rate: None,
            next_funding_time_us: None,
        }
    } else {
        ObservationPayload::ExecutedTrade {
            side: TradeSide::Buy,
            price: 100.0,
            total_quantity: 1.0,
        }
    };
    ObservationWorkItem {
        point: Default::default(),
        observation: Observation::new(
            ObservationHeader::new(
                if reserved {
                    DataClass::ProviderAggregateSample
                } else {
                    DataClass::DirectMarketEvent
                },
                family,
                ProviderSampleIdentity::new(source, sequence, 100, 101).unwrap(),
                [],
            ),
            payload,
        ),
        settings: settings.clone(),
        admitted_at_us: 101,
        capture_binding: CaptureBinding::unbound(),
    }
}

#[test]
fn disabled_channel_cannot_reserve_payload_slots_at_any_configured_capacity() {
    for capacity in [1, 8_192, 16_384] {
        let settings = settings(false, capacity);
        let (ingress, mut receiver) = ObservationIngress::bounded(settings.clone());
        let partition =
            &ingress.partitions[usize::from(ObservationFamily::ExecutedTrade.code() - 1)];
        assert_eq!(partition.telemetry.capacity, capacity);
        assert!(
            matches!(
                partition
                    .sender
                    .try_send(item(&settings, ObservationFamily::ExecutedTrade, 1)),
                Err(std::sync::mpsc::TrySendError::Full(_))
            ),
            "an inactive channel must have no payload buffer, regardless of configured capacity"
        );
        assert!(
            receiver.try_next().is_none(),
            "inactive input must not be delivered"
        );
    }
}

#[test]
fn disabled_publication_and_loss_refuse_before_callbacks_or_state_mutation() {
    let settings = settings(false, 2);
    let (ingress, mut receiver) = ObservationIngress::bounded(settings.clone());
    let before = ingress.snapshot();
    assert_eq!(
        ingress.try_publish_observed(
            item(&settings, ObservationFamily::ExecutedTrade, 1),
            |_| panic!("disabled publication reached an admission callback"),
        ),
        IngressOutcome::Unavailable
    );
    ingress.record_loss_observed(
        ObservationIngressLoss {
            family: ObservationFamily::ExecutedTrade,
            source_generation: 3,
            provider_sequence: 2,
            event_time_us: 100,
            receive_time_us: 101,
        },
        |_| panic!("disabled loss reached an admission callback"),
    );
    assert_eq!(ingress.snapshot(), before);
    assert!(ingress.take_losses().is_empty());
    assert!(receiver.try_next().is_none());
    assert!(Arc::ptr_eq(&ingress.settings, &settings));
}

#[test]
fn enabled_and_reserved_channels_keep_exact_capacity_loss_and_full_settings() {
    for family in [
        ObservationFamily::ExecutedTrade,
        ObservationFamily::DerivedMetric,
    ] {
        let settings = settings(family == ObservationFamily::ExecutedTrade, 2);
        let (ingress, mut receiver) = ObservationIngress::bounded(settings.clone());
        for sequence in 1..=2 {
            assert_eq!(
                ingress.try_publish(item(&settings, family, sequence)),
                IngressOutcome::Accepted
            );
        }
        assert_eq!(
            ingress.try_publish(item(&settings, family, 3)),
            IngressOutcome::Full
        );
        for sequence in 1..=2 {
            let received = receiver.try_next().unwrap();
            assert!(Arc::ptr_eq(&received.settings, &settings));
            assert_eq!(
                received.observation.header.sample.provider_sequence,
                sequence
            );
        }
        assert!(receiver.try_next().is_none());
        let snapshot = ingress.snapshot();
        let telemetry = snapshot.family(family).unwrap();
        assert_eq!(
            (telemetry.capacity, telemetry.high_water, telemetry.depth),
            (2, 2, 0)
        );
        assert_eq!(
            (
                telemetry.drops,
                telemetry.loss_boundaries,
                telemetry.lineage_overflow
            ),
            (1, 1, 0)
        );
        let losses = ingress.take_losses();
        assert_eq!(losses.len(), 1);
        assert_eq!(losses[0].family, family);
        assert_eq!(losses[0].provider_sequence, 3);
    }
}
