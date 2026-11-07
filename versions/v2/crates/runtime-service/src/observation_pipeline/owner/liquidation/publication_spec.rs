use super::*;
use v2_market_observation::ObservationSnapshot;

#[test]
fn actual_owner_publication_copies_cached_liquidation_even_while_quality_is_busy() {
    let mut fixture = Fixture::new();
    fixture.publish(1, crate::now_us() - 1_000);
    fixture.consume();
    let expected = fixture.state.liquidation.snapshot().unwrap();
    let tracker = fixture.state.ingress.liquidation_loss().unwrap();
    tracker.with_lock_for_test(|| fixture.state.publish());
    let actual = fixture.state.cache.try_snapshot().unwrap();
    println!(
        "observation_snapshot_bytes={}",
        std::mem::size_of_val(&*actual)
    );
    assert_eq!(actual.liquidation, Some(expected));
    assert_eq!(actual.settings_revision, fixture.state.settings.revision());
    assert_eq!(
        actual.settings_fingerprint,
        fixture.state.settings.fingerprint()
    );
    let frame = crate::observation_pipeline::status::encode_operator_appendix(&actual, None, 65536)
        .unwrap();
    assert!(frame.starts_with("obs1:"));
    assert!(actual.liquidation.unwrap().is_valid());
}

#[test]
fn actual_encoder_golden_uses_the_fixed_owner_output_without_family_telemetry() {
    let mut fixture = Fixture::new();
    let settings = fixture.state.settings.clone();
    for time in [1_000_000, 2_000_000] {
        assert!(
            fixture
                .state
                .liquidation
                .apply(&item(&settings, 1, time), time)
        );
    }
    let mut snapshot =
        ObservationSnapshot::empty(settings.revision(), settings.fingerprint(), 3_000_000);
    snapshot.liquidation = fixture.state.liquidation.snapshot();
    let frame =
        crate::observation_pipeline::status::encode_operator_appendix(&snapshot, None, 65536)
            .unwrap();
    println!("LIQUIDATION_OPERATOR_GOLDEN={frame}");
    assert_eq!(
        frame,
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../fixtures/liquidation-operator-schema1.txt"
        ))
        .trim()
    );
}
