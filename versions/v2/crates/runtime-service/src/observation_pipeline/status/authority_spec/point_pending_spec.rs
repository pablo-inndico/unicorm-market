//! Combined snapshot RED: queue attempts and quality cannot certify cached points.
use super::*;
use crate::observation_pipeline::{
    ingress::{AdmissionPhase, IngressOutcome},
    mapper::ObservationWorkItem,
};

fn newer(f: &Fixture, family: ObservationFamily) -> ObservationWorkItem {
    let (mut sample, payload) = match family {
        ObservationFamily::ReferencePrice => (
            f.reference_view.unwrap().mark.unwrap().fact.identity,
            ObservationPayload::ReferencePrice {
                mark_price: 60_070.0,
                index_price: Some(60_000.0),
                estimated_settle_price: None,
                funding_rate: None,
                next_funding_time_us: None,
            },
        ),
        ObservationFamily::CurrentOpenInterest => (
            f.oi_view.current.unwrap().identity,
            ObservationPayload::CurrentOpenInterest {
                open_interest_base: 15.0,
                requested_cadence_us: f.settings.candidate().open_interest_poll_us,
                observed_cadence_us: None,
                rate_limited: false,
            },
        ),
        _ => panic!("only declared point-data families"),
    };
    sample.source.source_generation += 1;
    sample.provider_sequence += 1;
    sample.event_time_us += 10;
    sample.receive_time_us += 10;
    f.bound_item(Observation::new(
        ObservationHeader::new(payload.data_class(), family, sample, []),
        payload,
    ))
}

fn independent_and_raw_same(
    before: &ObservationSnapshot,
    after: &ObservationSnapshot,
    family: ObservationFamily,
) {
    facts_same(before, after);
    for (old, next) in values(before).into_iter().zip(values(after)) {
        if !affected(old.identity.metric, family) {
            assert_eq!(old, next, "unrelated metric must remain exact");
        }
    }
}

fn dependants_unavailable(snapshot: &ObservationSnapshot, family: ObservationFamily) {
    for metric in values(snapshot) {
        if affected(metric.identity.metric, family) {
            assert!(
                metric.value.is_none(),
                "{:?} was certified without a current applied point",
                metric.identity.metric
            );
            assert_ne!(metric.availability, A::Authoritative);
        }
    }
}

fn dependants_healthy(snapshot: &ObservationSnapshot, family: ObservationFamily) {
    for metric in values(snapshot) {
        if affected(metric.identity.metric, family) {
            assert!(metric.value.is_some(), "baseline target must have a value");
            assert_eq!(metric.availability, A::Authoritative);
        }
    }
}

fn failed_newer_send(family: ObservationFamily) {
    let f = Fixture::new();
    let baseline = f.publish(R::RecordingDisabled);
    dependants_healthy(&baseline, family);
    f.saturate(family);
    assert_eq!(
        f.ingress.try_publish(newer(&f, family)),
        IngressOutcome::Full
    );
    let after = f.publish(R::RecordingDisabled);
    independent_and_raw_same(&baseline, &after, family);
    let ingress = f.ingress.snapshot();
    let row = ingress.family(family).unwrap();
    assert_eq!(
        row.generation, 1,
        "failed enqueue cannot advance admitted epoch"
    );
    assert_eq!(
        row.drops, 2,
        "a failed newer attempt must retain both losses"
    );
}

fn before_send(family: ObservationFamily) {
    let f = Fixture::new();
    let baseline = f.publish(R::RecordingDisabled);
    dependants_healthy(&baseline, family);
    f.saturate(family);
    let outcome = f.ingress.try_publish_observed(newer(&f, family), |phase| {
        if phase == AdmissionPhase::BeforeSend {
            let during = f.publish(R::RecordingDisabled);
            independent_and_raw_same(&baseline, &during, family);
            dependants_unavailable(&during, family);
        }
    });
    assert_eq!(outcome, IngressOutcome::Full);
}

fn queued_newer_point(family: ObservationFamily) {
    let f = Fixture::new();
    let baseline = f.publish(R::RecordingDisabled);
    dependants_healthy(&baseline, family);
    assert_eq!(
        f.ingress.try_publish(newer(&f, family)),
        IngressOutcome::Accepted
    );
    let after = f.publish(R::RecordingDisabled);
    independent_and_raw_same(&baseline, &after, family);
    dependants_unavailable(&after, family);
}

#[test]
fn failed_newer_mark_enqueue_cannot_advance_healthy_frontier() {
    failed_newer_send(ObservationFamily::ReferencePrice);
}

#[test]
fn failed_newer_oi_enqueue_cannot_advance_healthy_frontier() {
    failed_newer_send(ObservationFamily::CurrentOpenInterest);
}

#[test]
fn mark_before_send_cannot_clear_existing_loss_and_reopen_old_metrics() {
    before_send(ObservationFamily::ReferencePrice);
}

#[test]
fn oi_before_send_cannot_clear_existing_loss_and_reopen_old_metrics() {
    before_send(ObservationFamily::CurrentOpenInterest);
}

#[test]
fn queued_newer_mark_cannot_certify_older_cached_inputs() {
    queued_newer_point(ObservationFamily::ReferencePrice);
}

#[test]
fn queued_newer_oi_cannot_certify_older_cached_inputs() {
    queued_newer_point(ObservationFamily::CurrentOpenInterest);
}

#[test]
fn newer_oi_quality_cannot_supply_a_missing_numeric_point() {
    let f = Fixture::new();
    let baseline = f.publish(R::RecordingDisabled);
    dependants_healthy(&baseline, ObservationFamily::CurrentOpenInterest);
    let previous = f.oi_view.current.unwrap().identity;
    let status = v2_market_data_binance::OpenInterestStatus {
        samples: 1,
        last_sample_us: previous.receive_time_us + 10,
        channel_capacity: 16,
        channel_high_water: 1,
        request_latency: v2_runtime_core::LatencyDistribution {
            current_us: Some(1),
            count: 1,
            capacity: 16,
            p50_us: Some(1),
            p95_us: Some(1),
            p99_us: Some(1),
            max_us: Some(1),
            readiness: v2_runtime_core::LatencyReadiness::Ready,
            rejected_samples: 0,
        },
        ..Default::default()
    };
    let quality = crate::observation_pipeline::open_interest_source::map_current_quality(
        &status,
        &f.settings,
        previous.source.source_generation + 1,
        1,
        previous.receive_time_us + 10,
    )
    .unwrap();
    assert_eq!(quality.header.data_class, DataClass::QualityMetadata);
    assert_eq!(
        f.ingress.try_publish(
            crate::observation_pipeline::point_transport::oi_quality_item(
                &f.ingress,
                &status,
                &crate::observation_pipeline::status::point_currency_spec::fixture::source(
                    &f.settings,
                    previous.source.source_generation + 1
                ),
                &f.settings,
                1,
                previous.receive_time_us + 10
            )
            .unwrap()
        ),
        IngressOutcome::Accepted
    );
    let after = f.publish(R::RecordingDisabled);
    independent_and_raw_same(&baseline, &after, ObservationFamily::CurrentOpenInterest);
    dependants_unavailable(&after, ObservationFamily::CurrentOpenInterest);
}
