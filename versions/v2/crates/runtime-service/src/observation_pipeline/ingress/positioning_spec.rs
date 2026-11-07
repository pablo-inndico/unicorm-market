use super::*;
use crate::observation_pipeline::mapper;
use v2_market_observation::{
    DataClass, IdentityProvenance, MarketFamily, Observation, ObservationFamily, ObservationHeader,
    ObservationPayload, PairIdentity, ProviderSampleIdentity, SourceIdentity, SourceRoute, VenueId,
    positioning::GlobalAccountRatioDetails,
};
use v2_runtime_core::{SettingsCandidate, SettingsPort};
fn item(s: &v2_runtime_core::SharedSettingsSnapshot) -> ObservationWorkItem {
    let source = SourceIdentity::new(
        VenueId::Binance,
        MarketFamily::UsdM,
        PairIdentity::new("BTCUSDT").unwrap(),
        SourceRoute::GlobalAccountRatio,
        IdentityProvenance::PayloadVerified,
        1,
        s.revision(),
        s.fingerprint(),
    );
    let o = Observation::new(
        ObservationHeader::new(
            DataClass::ProviderAggregateSample,
            ObservationFamily::GlobalAccountRatio,
            ProviderSampleIdentity::new(source, 0, 100, 110).unwrap(),
            [],
        ),
        ObservationPayload::GlobalAccountRatioDetails(GlobalAccountRatioDetails {
            long_short_ratio: 2.0,
            long_account_fraction: 0.6,
            short_account_fraction: 0.3,
            period_us: 300_000_000,
            period_end_us: 100,
            request_started_us: 109,
            request_sequence: 1,
        }),
    );
    mapper::direct_work_item(o, s).unwrap()
}
#[test]
fn full_retry_preserves_item_without_counting_a_loss_or_double_delivery() {
    let mut c = SettingsCandidate::minimal("BTCUSDT");
    c.observation_policy.global_account_ratio_sampler = true;
    c.observation_policy.sampled_queue_capacity = 1;
    let s = SettingsPort::new().apply(c).unwrap();
    let (ingress, mut rx) = ObservationIngress::bounded(s.clone());
    ingress.try_publish_positioning(item(&s)).unwrap();
    let (outcome, pending) = ingress.try_publish_positioning(item(&s)).unwrap_err();
    assert_eq!(outcome, IngressOutcome::Full);
    let t = ingress.snapshot();
    let f = t.family(ObservationFamily::GlobalAccountRatio).unwrap();
    assert_eq!(f.drops, 0);
    assert!(f.authoritative);
    rx.try_next().unwrap();
    ingress.try_publish_positioning(pending).unwrap();
    rx.try_next().unwrap();
    assert!(rx.try_next().is_none());
}
#[test]
fn foreign_arc_and_closed_admission_return_the_original_item() {
    let mut c = SettingsCandidate::minimal("BTCUSDT");
    c.observation_policy.global_account_ratio_sampler = true;
    let s = SettingsPort::new().apply(c).unwrap();
    let (ingress, _rx) = ObservationIngress::bounded(s.clone());
    let other = std::sync::Arc::new((*s).clone());
    let (_, p) = ingress.try_publish_positioning(item(&other)).unwrap_err();
    assert!(std::sync::Arc::ptr_eq(&p.settings, &other));
    ingress.close();
    assert!(ingress.try_publish_positioning(item(&s)).is_err());
}

#[test]
fn newer_generation_full_preserves_existing_loss_until_an_item_is_accepted() {
    let mut candidate = SettingsCandidate::minimal("BTCUSDT");
    candidate.observation_policy.global_account_ratio_sampler = true;
    candidate.observation_policy.sampled_queue_capacity = 1;
    let settings = SettingsPort::new().apply(candidate).unwrap();
    let (ingress, mut receiver) = ObservationIngress::bounded(settings.clone());
    ingress.try_publish_positioning(item(&settings)).unwrap();
    assert_eq!(ingress.try_publish(item(&settings)), IngressOutcome::Full);
    let before = *ingress
        .snapshot()
        .family(ObservationFamily::GlobalAccountRatio)
        .unwrap();
    assert!(before.drops > 0);
    let mut newer = item(&settings);
    newer.observation.header.sample.source.source_generation = 2;
    let (outcome, pending) = ingress.try_publish_positioning(newer).unwrap_err();
    assert_eq!(outcome, IngressOutcome::Full);
    let after = *ingress
        .snapshot()
        .family(ObservationFamily::GlobalAccountRatio)
        .unwrap();
    assert_eq!(
        before, after,
        "Full has no generation/loss/readiness commit"
    );
    receiver.try_next().unwrap();
    ingress.try_publish_positioning(pending).unwrap();
    let accepted = *ingress
        .snapshot()
        .family(ObservationFamily::GlobalAccountRatio)
        .unwrap();
    assert_eq!(accepted.generation, 2);
    assert_eq!(accepted.drops, 0);
}
