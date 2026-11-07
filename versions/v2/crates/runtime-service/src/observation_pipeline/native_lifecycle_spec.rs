use super::*;

#[test]
fn source_held_previous_payload_requires_metadata_only_replacement() {
    let port = SettingsPort::new();
    let mut candidate = SettingsCandidate::minimal("BTCUSDT");
    candidate.observation_policy.executed_trade_bridge = true;
    let a = port.apply(candidate.clone()).unwrap();
    let pipeline = ObservationPipeline::new();
    apply_settings_with_retry(&pipeline, &a);
    let held_source_a = pipeline.active_ingress_for_test();
    let previous_completion = pipeline.active_completion();

    candidate.stale_after_us += 1;
    let b = port.apply(candidate).unwrap();
    // This retry is only the existing exclusive-install contract. Once B is
    // committed, held A must force Pending rather than a second payload.
    let install_deadline = Instant::now() + Duration::from_secs(2);
    while !pipeline.apply_settings(b.clone()) {
        assert!(
            Instant::now() < install_deadline,
            "B installation did not commit"
        );
        std::thread::yield_now();
    }
    let admission = pipeline.try_publish_direct(direct_trade(&b, 1, 1, crate::now_us()), &b);

    drop(held_source_a);
    let disabled = port.apply(SettingsCandidate::minimal("BTCUSDT")).unwrap();
    apply_settings_with_retry(&pipeline, &disabled);
    let deadline = Instant::now() + Duration::from_secs(2);
    while !previous_completion.finished() {
        assert!(
            Instant::now() < deadline,
            "previous owner application cleanup did not finish"
        );
        std::thread::yield_now();
    }
    assert_eq!(
        admission,
        IngressOutcome::Unavailable,
        "held old source payload did not prevent allocating/admitting a second ordinary payload"
    );
}
