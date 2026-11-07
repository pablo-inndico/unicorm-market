use super::*;

#[test]
fn producer_contention_preserves_positive_loss_lineage_under_opaque_quality() {
    let mut f = Fixture::new();
    f.publish(1, crate::now_us() - 1000);
    f.consume();
    let s = f.state.settings.clone();
    let now = f.state.liquidation.view().unwrap().assessed_at_us;
    let tracker = f.state.ingress.liquidation_loss().unwrap();
    let time = now + 1000;
    let source = item(&s, 1, time).observation.header.sample.source;
    tracker.with_lock_for_test(|| {
        assert!(f.state.ingress.record_scoped_liquidation_loss(
            ObservationIngressLoss {
                family: FAMILY,
                source_generation: 1,
                provider_sequence: 0,
                event_time_us: time,
                receive_time_us: time
            },
            source,
            &s
        ));
    });
    let quality = tracker.snapshot().unwrap();
    assert_eq!(quality.generation, 0);
    assert_eq!(quality.receive_time_us, 0);
    assert_eq!(quality.opaque_generation, 1);
    f.state.refresh_unit(now + 1, &mut |_| {});
    let expected = f.state.liquidation.view().unwrap();
    assert_eq!(expected.sides[1].notional, None);
    assert_eq!(expected.assessed_at_us, now + 1);
    let capture = f.capture();
    assert_eq!(capture.losses.len(), 1);
    assert_eq!(capture.losses[0].receive_time_us, time);
    assert_eq!(
        replay_liquidation_family(&f.root, &f.id, &s).unwrap(),
        Some(expected)
    );
}

#[test]
fn queued_input_at_expiry_keeps_the_original_watermark_and_one_raw_record() {
    let mut f = Fixture::new();
    let first = crate::now_us() - 2000;
    f.publish(1, first);
    f.consume();
    let queued = first + 1;
    f.publish(1, queued);
    let expiry = queued + f.state.settings.operation_profile().policy.fast_window_us;
    f.state.refresh_unit(expiry, &mut |_| {});
    f.consume();
    let expected = f.state.liquidation.view().unwrap();
    assert_eq!(expected.last_input_receive_time_us, Some(first));
    assert_eq!(expected.retained_samples, 0);
    assert_eq!(expected.sides[1].notional, None);
    assert_eq!(f.state.families[3].observed, 2);
    let capture = verify(&mut f);
    assert_eq!(
        capture
            .records
            .iter()
            .filter(|r| r.observation.header.sample.receive_time_us == queued
                && matches!(
                    r.observation.payload,
                    ObservationPayload::ForcedLiquidationDetails(_)
                ))
            .count(),
        1
    );
    assert_eq!(
        capture
            .records
            .iter()
            .filter(|r| r.observation.header.data_class != DataClass::QualityMetadata)
            .count(),
        2
    );
}
