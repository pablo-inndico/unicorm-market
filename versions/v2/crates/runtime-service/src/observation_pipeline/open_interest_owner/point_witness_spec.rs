use crate::observation_pipeline::{
    linked_recorder_supervisor::LinkedRecorderState, status::point_currency_spec::fixture::Harness,
};
use v2_market_observation::*;
#[test]
fn oi_witness_checks_complete_metric_contract_and_raw_numeric_word() {
    let mut h = Harness::new();
    h.send(true, 3, 1);
    h.send(false, 7, 2);
    h.send(false, 7, 3);
    let raw =
        h.oi.snapshot(None, LinkedRecorderState::RecordingDisabled)
            .unwrap();
    let read = h.ingress.snapshot();
    assert!(
        h.oi.point_witness()
            .qualify(&raw, read.point_currency.as_ref(), &h.settings)
            .2
    );
    for part in 0..6 {
        let mut changed = raw;
        match part {
            0 => changed.schema_version += 1,
            1 => changed.relative_change.identity.metric = MetricId::OpenInterestMarkedQuoteAmount,
            2 => {
                changed.relative_change.identity.formula =
                    FormulaId::OpenInterestMarkedQuoteAmountV1
            }
            3 => changed.relative_change.identity.window_us += 1,
            4 => {
                changed.relative_change.identity.unit =
                    v2_runtime_core::MeasurementUnit::BasisPoints
            }
            _ => changed.current.as_mut().unwrap().open_interest_base += 1.0,
        }
        assert!(
            !h.oi
                .point_witness()
                .qualify(&changed, read.point_currency.as_ref(), &h.settings)
                .2,
            "part {part}"
        );
    }
}

#[test]
fn accepted_unavailable_quality_vetoes_then_later_success_recovers_despite_failure_totals() {
    use crate::observation_pipeline::{
        ingress::IngressOutcome, point_transport, status::point_currency_spec::fixture::source,
    };
    let mut h = Harness::new();
    h.send(true, 1, 1);
    h.send(false, 2, 2);
    h.send(false, 2, 3);
    let binding = source(&h.settings, 2);
    let mut status =
        crate::observation_pipeline::status::point_currency_spec::fixture::quality_status(
            0, 1, true,
        );
    let item = point_transport::oi_quality_item(
        &h.ingress,
        &status,
        &binding,
        &h.settings,
        1,
        crate::now_us(),
    )
    .unwrap();
    assert_eq!(h.ingress.try_publish(item), IngressOutcome::Accepted);
    h.receive();
    let failed = h.publish().open_interest.unwrap();
    assert!(failed.relative_change.value.is_none() && failed.marked_quote_amount.value.is_none());
    status = crate::observation_pipeline::status::point_currency_spec::fixture::quality_status(
        2, 1, false,
    );
    let item = point_transport::oi_quality_item(
        &h.ingress,
        &status,
        &binding,
        &h.settings,
        2,
        crate::now_us(),
    )
    .unwrap();
    assert_eq!(h.ingress.try_publish(item), IngressOutcome::Accepted);
    h.receive();
    let recovered = h.publish().open_interest.unwrap();
    assert_eq!(recovered.current_quality.failures, 1);
    assert!(
        recovered.relative_change.value.is_some() && recovered.marked_quote_amount.value.is_some()
    );
}

#[test]
fn older_same_epoch_snapshot_quality_cannot_bypass_typed_quality_floor() {
    use crate::observation_pipeline::{
        ingress::IngressOutcome,
        open_interest_source::current_status::CurrentOiStatus,
        point_transport,
        status::point_currency_spec::fixture::{quality_status, source},
    };
    let mut h = Harness::new();
    h.send(false, 2, 1);
    h.send(false, 2, 2);
    let binding = source(&h.settings, 2);
    let healthy = quality_status(2, 0, false);
    let item = point_transport::oi_quality_item(
        &h.ingress,
        &healthy,
        &binding,
        &h.settings,
        2,
        crate::now_us(),
    )
    .unwrap();
    assert_eq!(h.ingress.try_publish(item), IngressOutcome::Accepted);
    h.receive();
    let before = h.publish().open_interest.unwrap();
    let failed = quality_status(0, 1, true);
    *h.status.write().unwrap() = CurrentOiStatus::captured(failed, binding, h.settings.clone(), 1);
    let after = h.publish().open_interest.unwrap();
    assert_eq!(after.current_quality, before.current_quality);
    assert!(after.relative_change.value.is_some());
}
