use super::*;
use v2_market_observation::*;
mod fixture;
use fixture::{Fixture, Input};

#[test]
fn rich_futures_generation_two_does_not_retire_spot_compatibility_one() {
    let mut f = Fixture::new();
    assert_eq!(
        f.ingress.try_publish(f.item(Input::RichFutures, 2, 1, 4.0)),
        IngressOutcome::Accepted
    );
    f.consume();
    assert_eq!(
        f.ingress
            .try_publish(f.item(Input::CompatibilitySpot, 1, 2, 1.0)),
        IngressOutcome::Accepted,
        "independent Spot compatibility counter is not a retired Futures recovery"
    );
}

#[test]
fn rich_futures_generation_two_does_not_retire_futures_compatibility_one() {
    let mut f = Fixture::new();
    assert_eq!(
        f.ingress.try_publish(f.item(Input::RichFutures, 2, 1, 4.0)),
        IngressOutcome::Accepted
    );
    f.consume();
    assert_eq!(
        f.ingress
            .try_publish(f.item(Input::CompatibilityFutures, 1, 2, 1.0)),
        IngressOutcome::Accepted,
        "ordinary compatibility and rich recovery counters have distinct namespaces"
    );
}

#[test]
fn failed_new_generation_send_keeps_the_current_admitted_generation_and_loss() {
    let mut f = Fixture::new();
    f.seed();
    assert_eq!(
        f.ingress.try_publish(f.item(Input::RichFutures, 1, 2, 4.0)),
        IngressOutcome::Accepted
    );
    assert_eq!(
        f.ingress.try_publish(f.item(Input::RichFutures, 2, 3, 4.0)),
        IngressOutcome::Full
    );
    let current = f.current_ingress();
    assert_eq!(
        current.generation, 1,
        "a failed send is not a successful handoff"
    );
    assert!(!current.authoritative);
    assert!(current.drops > 0);
}

#[test]
fn queued_new_generation_cannot_authorize_the_old_rpi_cache_before_application() {
    let mut f = Fixture::new();
    f.seed();
    assert_eq!(
        f.ingress.try_publish(f.item(Input::RichFutures, 2, 2, 9.0)),
        IngressOutcome::Accepted
    );
    assert!(
        f.publish(),
        "uncontended publication must expose pending quality"
    );
    assert!(
        f.snapshot().metrics.iter().all(|m| m.value.is_none()),
        "enqueue alone cannot authorize metrics calculated from the older source"
    );
}

#[test]
fn before_send_cannot_reopen_old_metric_authority_by_clearing_loss() {
    let mut f = Fixture::new();
    f.seed();
    f.lose_first_epoch();
    let item = f.item(Input::RichFutures, 2, 10, 4.0);
    assert_eq!(
        f.ingress.try_publish_observed(item, |phase| {
            if phase == AdmissionPhase::BeforeSend {
                assert!(f.publish(), "uncontended loss publication must succeed");
                assert!(
                    f.snapshot().metrics.iter().all(|m| m.value.is_none()),
                    "old cache became authoritative before replacement send"
                );
            }
        }),
        IngressOutcome::Accepted
    );
}

#[test]
fn family_processing_does_not_compare_spot_and_rich_futures_generations() {
    let mut f = Fixture::new();
    assert!(f.apply_owned(&f.item(Input::RichFutures, 2, 1, 4.0)));
    assert!(
        f.apply_owned(&f.item(Input::CompatibilitySpot, 1, 2, 1.0)),
        "the family owner also needs namespace-specific retirement"
    );
    assert_eq!(f.families[0].observed, 2);
}

#[test]
fn retired_generation_within_the_same_rich_namespace_stays_rejected() {
    let mut f = Fixture::new();
    assert_eq!(
        f.ingress.try_publish(f.item(Input::RichFutures, 2, 1, 4.0)),
        IngressOutcome::Accepted
    );
    f.consume();
    assert_eq!(
        f.ingress.try_publish(f.item(Input::RichFutures, 1, 2, 4.0)),
        IngressOutcome::Unavailable
    );
}

#[test]
fn loss_from_a_failed_generation_survives_a_later_success_of_that_generation() {
    let mut f = Fixture::new();
    f.seed();
    assert_eq!(
        f.ingress.try_publish(f.item(Input::RichFutures, 1, 2, 4.0)),
        IngressOutcome::Accepted
    );
    assert_eq!(
        f.ingress.try_publish(f.item(Input::RichFutures, 2, 3, 4.0)),
        IngressOutcome::Full
    );
    f.consume();
    assert_eq!(
        f.ingress.try_publish(f.item(Input::RichFutures, 2, 4, 4.0)),
        IngressOutcome::Accepted
    );
    assert!(!f.current_ingress().authoritative);
    assert!(f.current_ingress().drops > 0);
}

#[test]
fn receiver_can_apply_replacement_before_sender_returns_without_republishing_old_values() {
    let mut f = Fixture::new();
    f.seed();
    let ingress = f.ingress.clone();
    let item = f.item(Input::RichFutures, 2, 2, 9.0);
    let mut consumed = false;
    assert_eq!(
        ingress.try_publish_observed(item, |phase| {
            if phase == AdmissionPhase::AfterSend {
                f.consume();
                consumed = true;
                assert!(f.publish(), "consumed replacement must be observable");
                assert_eq!(f.snapshot().metrics[0].value, Some(6.0));
            }
        }),
        IngressOutcome::Accepted
    );
    assert!(consumed);
    assert!(f.publish());
    assert_eq!(f.snapshot().metrics[0].value, Some(6.0));
}

#[test]
fn receiver_can_apply_before_admission_metadata_and_remains_unqualified_until_commit() {
    let mut f = Fixture::new();
    f.seed();
    let ingress = f.ingress.clone();
    let replacement = f.item(Input::RichFutures, 2, 2, 9.0);
    let mut consumed = false;
    assert_eq!(
        ingress.try_publish_observed(replacement, |phase| {
            if phase == AdmissionPhase::AfterEnqueue {
                f.consume();
                consumed = true;
                assert!(f.publish());
                assert!(f.snapshot().metrics.iter().all(|m| m.value.is_none()));
            }
        }),
        IngressOutcome::Accepted
    );
    assert!(consumed);
    assert!(f.publish());
    assert_eq!(f.snapshot().metrics[0].value, Some(6.0));
}

#[test]
fn foreign_market_cannot_reset_the_usdm_accumulator_or_its_actual_input_witness() {
    let mut f = Fixture::new();
    f.seed();
    let before = f.rpi.metrics().to_vec();
    let witness = f.rpi.latest_fact();
    let mut coinm = f.item(Input::RichFutures, 9, 2, 9.0);
    coinm.observation.header.sample.source.market_family = MarketFamily::CoinM;
    assert_eq!(
        f.rpi.apply(&coinm),
        Some(RpiReducerOutcome::RejectedInvalid)
    );
    assert_eq!(f.rpi.metrics(), before);
    assert_eq!(f.rpi.latest_fact(), witness);
    assert!(f.publish());
    assert_eq!(f.snapshot().metrics[0].value, Some(1.0));
}

#[test]
fn newer_matching_application_recovers_currency_without_erasing_lifetime_loss() {
    let mut f = Fixture::new();
    f.seed();
    assert_eq!(
        f.ingress.try_publish(f.item(Input::RichFutures, 1, 2, 4.0)),
        IngressOutcome::Accepted
    );
    assert_eq!(
        f.ingress.try_publish(f.item(Input::RichFutures, 2, 3, 4.0)),
        IngressOutcome::Full
    );
    f.consume();
    assert_eq!(
        f.ingress.try_publish(f.item(Input::RichFutures, 3, 4, 9.0)),
        IngressOutcome::Accepted
    );
    f.consume();
    assert!(f.publish());
    assert_eq!(
        f.current_ingress().drops,
        1,
        "lifetime receipt is never cleared"
    );
    assert!(f.current_ingress().authoritative);
    assert_eq!(f.snapshot().metrics[0].value, Some(6.0));
}

#[test]
fn ordinary_declared_futures_cannot_escape_the_rich_physical_retirement_frontier() {
    let mut f = Fixture::new();
    assert_eq!(
        f.ingress.try_publish(f.item(Input::RichFutures, 2, 1, 4.0)),
        IngressOutcome::Accepted
    );
    f.consume();
    let mut ordinary = f.item(Input::CompatibilityFutures, 1, 2, 1.0);
    ordinary.observation.header.sample.source.provenance = IdentityProvenance::PayloadVerified;
    assert_eq!(f.ingress.try_publish(ordinary), IngressOutcome::Unavailable);
}

#[test]
fn cold_numeric_cache_without_actual_input_witness_cannot_reacquire_online_authority() {
    use crate::observation_pipeline::rpi_trade::{RpiTradeState, continuation::RpiShellCapture};
    let mut f = Fixture::new();
    f.seed();
    let before = f.rpi.metrics().to_vec();
    let cut = f.rpi.latest_fact().unwrap().header.sample.receive_time_us + 1;
    let capture = RpiShellCapture::try_from((&f.rpi, &f.settings, cut)).unwrap();
    f.rpi = RpiTradeState::try_from((capture, &f.settings, cut)).unwrap();
    assert_eq!(
        f.rpi.metrics(),
        before,
        "legacy numeric inspection remains exact"
    );
    assert_eq!(f.rpi.latest_fact(), None);
    assert!(f.publish());
    assert!(f.snapshot().metrics.iter().all(|m| m.value.is_none()));
    assert_eq!(
        f.ingress.try_publish(f.item(Input::RichFutures, 1, 2, 4.0)),
        IngressOutcome::Accepted
    );
    f.consume();
    assert_eq!(
        f.rpi.metrics()[0].value,
        Some(2.0),
        "raw legacy continuation remains exact"
    );
    assert!(f.publish());
    assert_eq!(
        f.snapshot().metrics[0].value,
        None,
        "one fresh row cannot certify the restored contributions still in this window"
    );
    assert_eq!(f.rpi.latest_fact(), None);
    assert_eq!(
        f.ingress.try_publish(f.item(Input::RichFutures, 2, 3, 4.0)),
        IngressOutcome::Accepted
    );
    f.consume();
    assert!(f.rpi.latest_fact().is_some());
    assert!(f.publish());
    assert_eq!(f.snapshot().metrics[0].value, Some(1.0));
}

#[test]
fn a_loss_between_currency_and_family_reads_cannot_publish_a_torn_clean_frontier() {
    Fixture::assert_coherent_snapshot_during_loss();
}
