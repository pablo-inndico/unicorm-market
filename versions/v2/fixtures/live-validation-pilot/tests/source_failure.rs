use live_validation_pilot::source_has_failed;
#[test]
fn a_known_refusal_after_traffic_is_not_reported_as_successful_completion() {
    assert!(source_has_failed(
        "Unavailable",
        "public source refused",
        1,
        20
    ));
    assert!(source_has_failed("Connecting", "retrying", 0, 30));
    assert!(!source_has_failed("Recovering", "sequence gap", 100, 40));
    assert!(!source_has_failed(
        "Unavailable",
        "waiting for adapter",
        0,
        1
    ));
}
