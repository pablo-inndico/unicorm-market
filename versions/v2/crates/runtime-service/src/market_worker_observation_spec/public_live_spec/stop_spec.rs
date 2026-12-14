#![cfg(all(test, unix))]
//! Short real-source stop proof; transport health is not its acceptance gate.
use super::*;

#[test]
#[ignore = "one short real public lifecycle proof; owned root and external network required"]
fn real_public_observation_and_depth_retire_without_a_long_acquisition() {
    assert!(!cfg!(debug_assertions), "release artifact required");
    let mut probe = setup::Probe::start();
    let startup = Instant::now() + Duration::from_secs(20);
    while !probe.observation.ordinary_ready_for_test(&probe.settings) {
        assert!(
            Instant::now() < startup,
            "INTERNAL owner activation deadline"
        );
        probe.turn();
    }
    let completion = probe.observation.active_completion();
    let epoch = Instant::now();
    while epoch.elapsed() < Duration::from_secs(3) {
        probe.turn();
    }
    assert!(probe.worker.public_adapter.is_some());
    assert!(probe.worker.market_adapter.is_some());
    assert!(probe.worker.spot_adapter.is_some());
    assert!(probe.worker.interest_poller.is_some());
    {
        let state = probe.state.lock().unwrap();
        println!(
            "PUBLIC_STOP_SOURCE_STATE normal={:?} futures={:?} spot={:?} current_oi={:?} availability_is_not_lifecycle_failure=true",
            state
                .market_status
                .as_ref()
                .map(|s| (&s.state, s.received_events, s.parse_errors)),
            state.futures_market_status.as_ref().map(|s| (
                &s.state,
                s.received_events,
                s.parse_errors
            )),
            state
                .spot_status
                .as_ref()
                .map(|s| (&s.state, s.received_events, s.parse_errors)),
            state.open_interest_status,
        );
    }
    let observed_us = epoch.elapsed().as_micros();
    let stop = Instant::now();
    probe.disable();
    probe.finish_disabled(|| completion.finished(), stop + Duration::from_secs(20));
    assert_eq!(completion.joined_cleanup_ok_for_test(), Some(true));
    assert!(probe.worker.retired_depth_adapters.is_empty());
    assert!(!probe.root.join("base").exists() && !probe.root.join("companion").exists());
    let diagnostic = probe.observation.take_completion_diagnostic(&mut None);
    println!(
        "PUBLIC_STOP_COMPLETE old_owner_joined_cleanup_ok=true retired_depth=0 stop_us={} observed_us={} recording=false dataset_roots_absent=true legacy_workers=process_reap diagnostic={diagnostic:?}",
        stop.elapsed().as_micros(),
        observed_us,
    );
}
