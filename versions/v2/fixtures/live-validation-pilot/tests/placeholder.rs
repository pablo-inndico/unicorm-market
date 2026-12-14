use live_validation_pilot::source_has_failed;
#[test]
fn a_startup_placeholder_is_not_a_known_public_source_refusal() {
    assert!(!source_has_failed(
        "UNAVAILABLE",
        "waiting for public market data",
        1,
        2
    ));
    assert!(source_has_failed(
        "UNAVAILABLE",
        "public source refused",
        1,
        2
    ));
}
