use super::*;
use v2_market_data_binance::ConnectionState;
use v2_runtime_core::LatencyDistribution;

fn status(state: ConnectionState, generation: u64, cause: Option<&str>) -> AdapterStatus {
    AdapterStatus {
        symbol: "BTCUSDT".to_owned(),
        state,
        source: "binance-public-futures".to_owned(),
        last_event_us: 0,
        last_sequence: 0,
        received_events: 0,
        parse_errors: 0,
        reconnects: 0,
        recovery_attempts: 0,
        reason: None,
        receive_lag_us: 0,
        receive_latency: LatencyDistribution::default(),
        observed_cadence_us: None,
        channel_capacity: 1024,
        channel_depth: 0,
        channel_high_water: 0,
        drops: 0,
        source_generation: generation,
        last_first_update_id: 0,
        last_previous_final_update_id: 0,
        loss_boundaries: 0,
        loss_source_generation: 0,
        loss_first_update_id: 0,
        loss_final_update_id: 0,
        loss_previous_final_update_id: 0,
        loss_lineage_overflows: 0,
        recovery_age_us: 0,
        recovery_cause: cause.map(str::to_owned),
    }
}

fn transitions(trail: &TransportTrail) -> Vec<Value> {
    trail.to_json()["transitions"].as_array().unwrap().clone()
}

#[test]
fn unchanged_routes_add_nothing_and_each_change_is_stamped() {
    let mut trail = TransportTrail::default();
    let live = status(ConnectionState::Streaming, 3, None);
    trail.observe(Some(&live), None, 10);
    trail.observe(Some(&live), None, 20);
    assert_eq!(
        transitions(&trail).len(),
        1,
        "a route never seen is not a change"
    );

    let mut busy = live.clone();
    busy.last_event_us = 99;
    busy.channel_depth = 7;
    trail.observe(Some(&busy), None, 30);
    assert_eq!(
        transitions(&trail).len(),
        1,
        "traffic counters are not transitions"
    );

    let lost = status(ConnectionState::Recovering, 4, Some("transport"));
    trail.observe(Some(&lost), None, 40);
    let rows = transitions(&trail);
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[1]["at_us"], 40);
    assert_eq!(rows[1]["route"], "depth");
    assert_eq!(rows[1]["source_generation"], 4);
    assert_eq!(rows[1]["recovery_cause"], "transport");

    trail.observe(None, None, 50);
    assert_eq!(
        transitions(&trail)[2]["state"],
        "Absent",
        "a vanished route is a change"
    );
}

#[test]
fn the_trail_keeps_only_the_newest_transitions_and_counts_the_rest() {
    let mut trail = TransportTrail::default();
    for generation in 0..(TRAIL_CAPACITY as u64 + 5) {
        let s = status(ConnectionState::Streaming, generation, None);
        trail.observe(Some(&s), Some(&s), generation);
    }
    let json = trail.to_json();
    let rows = json["transitions"].as_array().unwrap();
    assert_eq!(rows.len(), TRAIL_CAPACITY);
    assert_eq!(
        json["dropped"],
        (TRAIL_CAPACITY as u64 + 5) * 2 - TRAIL_CAPACITY as u64
    );
    assert_eq!(
        rows.last().unwrap()["source_generation"],
        TRAIL_CAPACITY as u64 + 4
    );
}

#[test]
fn an_exited_worker_is_recorded_with_its_reason() {
    let mut trail = TransportTrail::default();
    let mut gone = status(ConnectionState::Unavailable, 9, Some("snapshot"));
    gone.reason = Some("worker disconnected".to_owned());
    trail.observe(Some(&gone), None, 5);
    let rows = transitions(&trail);
    assert_eq!(rows[0]["state"], "Unavailable");
    assert_eq!(rows[0]["reason"], "worker disconnected");
}
