use crate::observation_pipeline::ingress::IngressOutcome;
use crate::observation_pipeline::status::point_currency_spec::fixture::Harness;
use std::sync::Arc;
use v2_market_observation::*;

#[test]
fn foreign_ingress_equal_settings_and_mutated_sealed_input_are_rejected_before_mutation() {
    let h = Harness::new();
    let (foreign, _) = super::super::ObservationIngress::bounded(h.settings.clone());
    let item = h.item(true, 1, 1);
    assert_eq!(
        foreign.try_publish(item.clone()),
        IngressOutcome::Unavailable
    );
    for part in 0..4 {
        let mut changed = item.clone();
        match part {
            0 => changed.observation.header.sample.source.source_generation += 1,
            1 => changed.observation.header.schema_version += 1,
            2 => {
                if let ObservationPayload::ReferencePrice { mark_price, .. } =
                    &mut changed.observation.payload
                {
                    *mark_price += 1.0;
                }
            }
            _ => changed.settings = Arc::new((*h.settings).clone()),
        }
        assert_eq!(h.ingress.try_publish(changed), IngressOutcome::Unavailable);
    }
    let row = *h
        .ingress
        .snapshot()
        .family(ObservationFamily::ReferencePrice)
        .unwrap();
    assert_eq!((row.generation, row.depth, row.drops), (0, 0, 0));
}
#[test]
fn trusted_quality_retires_epoch_without_admitting_data() {
    let mut h = Harness::new();
    h.send(false, 1, 1);
    let source =
        crate::observation_pipeline::status::point_currency_spec::fixture::source(&h.settings, 2);
    let item = crate::observation_pipeline::point_transport::oi_quality_item(
        &h.ingress,
        &crate::observation_pipeline::status::point_currency_spec::fixture::quality_status(
            0, 0, false,
        ),
        &source,
        &h.settings,
        1,
        crate::now_us(),
    )
    .unwrap();
    assert_eq!(h.ingress.try_publish(item), IngressOutcome::Accepted);
    let read = h.ingress.snapshot();
    let oi = read
        .point_currency
        .as_ref()
        .unwrap()
        .role(super::super::point_currency::PointRole::Oi)
        .unwrap();
    assert_eq!((oi.known_epoch, oi.admitted_epoch), (2, 1));
    assert!(
        h.publish()
            .open_interest
            .unwrap()
            .relative_change
            .value
            .is_none()
    );
}

#[test]
fn altered_bound_quality_is_rejected_without_retiring_numeric_data() {
    let mut h = Harness::new();
    h.send(false, 1, 1);
    h.send(false, 1, 2);
    let source =
        crate::observation_pipeline::status::point_currency_spec::fixture::source(&h.settings, 2);
    let original = crate::observation_pipeline::point_transport::oi_quality_item(
        &h.ingress,
        &crate::observation_pipeline::status::point_currency_spec::fixture::quality_status(
            0, 0, false,
        ),
        &source,
        &h.settings,
        1,
        crate::now_us(),
    )
    .unwrap();
    let before = h.ingress.snapshot();
    for part in 0..3 {
        let mut item = original.clone();
        if let ObservationPayload::OpenInterestSourceQuality(value) = &mut item.observation.payload
        {
            match part {
                0 => value.samples += 1,
                1 => value.availability = ObservationAvailability::Authoritative,
                _ => value.limitations.insert(LimitationCode::RateLimited),
            }
        }
        assert_eq!(h.ingress.try_publish(item), IngressOutcome::Unavailable);
    }
    assert_eq!(h.ingress.snapshot(), before);
}
