use crate::observation_pipeline::status::point_currency_spec::fixture::Harness;
use v2_market_observation::*;
#[test]
fn max_partial_commit_never_advances_live_mark_or_index_witness() {
    let mut h = Harness::new();
    h.send(true, 1, 1);
    let cached = h.reference.snapshot().unwrap();
    h.reference.exhaust_admission_for_test();
    let item = h.item(true, 1, 2);
    assert!(h.reference.apply_item(&item, crate::now_us()).is_err());
    let read = h.ingress.snapshot();
    assert!(
        h.reference
            .point_witness()
            .qualify(&cached, read.point_currency.as_ref(), &h.settings)
            .2
    );
    let advanced = h.reference.reducer.snapshot(crate::now_us());
    assert!(
        !h.reference
            .point_witness()
            .qualify(&advanced, read.point_currency.as_ref(), &h.settings)
            .2
    );
}
#[test]
fn reference_witness_checks_complete_contract_and_exact_price_words() {
    let mut h = Harness::new();
    h.send(true, 1, 1);
    let raw = h.reference.snapshot().unwrap();
    let read = h.ingress.snapshot();
    for part in 0..6 {
        let mut changed = raw;
        match part {
            0 => changed.schema_version += 1,
            1 => changed.mark_index_premium.metric.identity.metric = MetricId::SpotPerpetualBasis,
            2 => {
                changed.mark_index_premium.metric.identity.formula = FormulaId::SpotPerpetualBasisV1
            }
            3 => changed.mark_index_premium.metric.identity.window_us += 1,
            4 => {
                changed.mark_index_premium.metric.identity.unit =
                    v2_runtime_core::MeasurementUnit::Ratio
            }
            _ => changed.mark.as_mut().unwrap().fact.price += 1.0,
        }
        assert!(
            !h.reference
                .point_witness()
                .qualify(&changed, read.point_currency.as_ref(), &h.settings)
                .2,
            "part {part}"
        );
    }
}

#[test]
fn mark_only_after_cold_restore_cannot_certify_retained_index() {
    use crate::observation_pipeline::reference_owner::continuation::ReferenceShellState;
    use crate::observation_pipeline::status::point_currency_spec::fixture::bound_item;
    let mut h = Harness::new();
    h.send(true, 1, 1);
    let cut = crate::now_us();
    let state = ReferenceShellState::try_from((&h.reference, &h.settings, cut)).unwrap();
    h.reference = super::super::ReferenceOwner::try_from((state, &h.settings, cut)).unwrap();
    let mut observation = h.item(true, 1, 2).observation;
    if let ObservationPayload::ReferencePrice { index_price, .. } = &mut observation.payload {
        *index_price = None;
    }
    let item = bound_item(&h.ingress, &h.settings, observation);
    assert_eq!(
        h.ingress.try_publish(item),
        crate::observation_pipeline::ingress::IngressOutcome::Accepted
    );
    h.receive();
    let snapshot = h.publish();
    assert!(snapshot.reference.unwrap().index.is_some());
    assert!(
        snapshot
            .reference
            .unwrap()
            .mark_index_premium
            .metric
            .value
            .is_none()
    );
    assert_ne!(
        snapshot.point_currency.as_ref().unwrap().index.state,
        PointCurrencyState::Current
    );
}
