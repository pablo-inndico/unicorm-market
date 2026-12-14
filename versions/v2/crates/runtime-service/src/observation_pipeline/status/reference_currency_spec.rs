use super::*;
use crate::observation_pipeline::ingress::{AdmissionPhase, IngressOutcome};
use v2_market_observation::*;
mod cold_spec;
mod fixture;
use fixture::{Fixture, Input, close};

#[test]
fn pending_rich_replacement_vetoes_old_basis_without_mutating_facts_history_or_held_arc() {
    let mut f = Fixture::new();
    f.seed(Input::Rich, 1);
    let before = f.publish();
    let raw = f.reference.snapshot();
    assert_eq!(
        f.ingress.try_publish(f.item(Input::Rich, 2, 3, 60_060.0)),
        IngressOutcome::Accepted
    );
    let pending = f.publish();
    assert_eq!(
        pending.reference.unwrap().spot_perpetual_basis.metric.value,
        None
    );
    assert!(
        pending
            .reference
            .unwrap()
            .spot_perpetual_basis
            .metric
            .limitations
            .contains(LimitationCode::SourceUnavailable)
    );
    assert_eq!(f.reference.snapshot(), raw);
    close(
        before.reference.unwrap().spot_perpetual_basis.metric.value,
        5.0,
    );
    assert_eq!(pending.reference.unwrap().periods, raw.unwrap().periods);
    assert_eq!(
        pending.reference.unwrap().mark_index_premium,
        raw.unwrap().mark_index_premium
    );
    f.consume();
    close(
        f.publish()
            .reference
            .unwrap()
            .spot_perpetual_basis
            .metric
            .value,
        10.0,
    );
}
#[test]
fn unrelated_mark_commit_cannot_renew_a_retired_futures_input() {
    let mut f = Fixture::new();
    f.seed(Input::Rich, 1);
    assert_eq!(
        f.ingress.try_publish(f.item(Input::Rich, 2, 3, 60_060.0)),
        IngressOutcome::Accepted
    );
    assert_eq!(
        f.ingress.try_publish(f.mark(4, 60_090.0)),
        IngressOutcome::Accepted
    );
    assert_eq!(
        f.consume(),
        ObservationFamily::ReferencePrice,
        "actual fair receiver services mark before pending trade"
    );
    let p = f.publish().reference.unwrap();
    close(p.mark_index_premium.metric.value, 15.0);
    assert_eq!(p.spot_perpetual_basis.metric.value, None);
}
#[test]
fn timer_cannot_certify_an_enqueued_replacement() {
    let mut f = Fixture::new();
    f.seed(Input::Rich, 1);
    assert_eq!(
        f.ingress.try_publish(f.item(Input::Rich, 2, 3, 60_060.0)),
        IngressOutcome::Accepted
    );
    f.reference
        .on_timer(f.reference.snapshot().unwrap().published_at_us)
        .unwrap();
    assert_eq!(
        f.publish()
            .reference
            .unwrap()
            .spot_perpetual_basis
            .metric
            .value,
        None
    );
}
#[test]
fn matching_sample_ids_do_not_certify_a_changed_cached_fact() {
    let mut f = Fixture::new();
    f.seed(Input::Rich, 1);
    let mut raw = f.reference.snapshot().unwrap();
    raw.spot_trade.as_mut().unwrap().fact.price += 1.0;
    assert_eq!(
        f.publish_raw(raw, &f.reference)
            .reference
            .unwrap()
            .spot_perpetual_basis
            .metric
            .value,
        None
    );
}
#[test]
fn assessment_input_must_match_the_committed_cached_fact() {
    let mut f = Fixture::new();
    f.seed(Input::Rich, 1);
    let mut raw = f.reference.snapshot().unwrap();
    raw.spot_perpetual_basis
        .reference_input
        .as_mut()
        .unwrap()
        .provider_sequence += 1;
    assert_eq!(
        f.publish_raw(raw, &f.reference)
            .reference
            .unwrap()
            .spot_perpetual_basis
            .metric
            .value,
        None
    );
}
#[test]
fn recovered_loss_frontier_needs_a_matching_reference_commit_before_reopening() {
    let mut f = Fixture::new();
    f.seed(Input::Rich, 1);
    assert_eq!(
        f.ingress.try_publish(f.item(Input::Rich, 1, 3, 60_030.0)),
        IngressOutcome::Accepted
    );
    assert_eq!(
        f.ingress.try_publish(f.item(Input::Rich, 2, 4, 60_060.0)),
        IngressOutcome::Full
    );
    f.consume();
    assert_eq!(
        f.ingress.try_publish(f.item(Input::Rich, 3, 5, 60_060.0)),
        IngressOutcome::Accepted
    );
    assert_eq!(
        f.publish()
            .reference
            .unwrap()
            .spot_perpetual_basis
            .metric
            .value,
        None
    );
    f.consume();
    close(
        f.publish()
            .reference
            .unwrap()
            .spot_perpetual_basis
            .metric
            .value,
        10.0,
    );
    assert_eq!(
        f.ingress
            .snapshot()
            .family(ObservationFamily::ExecutedTrade)
            .unwrap()
            .drops,
        1
    );
}
#[test]
fn independent_spot_one_and_futures_two_qualify_after_actual_commits() {
    let mut f = Fixture::new();
    f.seed(Input::Rich, 2);
    let p = f.publish().reference.unwrap();
    assert_eq!(
        p.spot_perpetual_basis
            .reference_input
            .unwrap()
            .source
            .source_generation,
        1
    );
    assert_eq!(
        p.spot_perpetual_basis
            .comparison_input
            .unwrap()
            .source
            .source_generation,
        2
    );
    close(p.spot_perpetual_basis.metric.value, 5.0);
}
#[test]
fn a_new_rich_namespace_does_not_retire_the_selected_compatibility_price() {
    let mut f = Fixture::new();
    f.seed(Input::Compatibility, 1);
    assert_eq!(
        f.ingress.try_publish(f.item(Input::Rich, 2, 3, 60_060.0)),
        IngressOutcome::Accepted
    );
    close(
        f.publish()
            .reference
            .unwrap()
            .spot_perpetual_basis
            .metric
            .value,
        5.0,
    );
    f.consume();
    close(
        f.publish()
            .reference
            .unwrap()
            .spot_perpetual_basis
            .metric
            .value,
        10.0,
    );
}
#[test]
fn receiver_before_admission_metadata_is_unqualified_then_reopens_after_commit() {
    let mut f = Fixture::new();
    f.seed(Input::Rich, 1);
    let ingress = f.ingress.clone();
    let item = f.item(Input::Rich, 2, 3, 60_060.0);
    let mut consumed = false;
    assert_eq!(
        ingress.try_publish_observed(item, |phase| {
            if phase == AdmissionPhase::AfterEnqueue {
                f.consume();
                consumed = true;
                assert_eq!(
                    f.publish()
                        .reference
                        .unwrap()
                        .spot_perpetual_basis
                        .metric
                        .value,
                    None
                );
            }
        }),
        IngressOutcome::Accepted
    );
    assert!(consumed);
    close(
        f.publish()
            .reference
            .unwrap()
            .spot_perpetual_basis
            .metric
            .value,
        10.0,
    );
}
