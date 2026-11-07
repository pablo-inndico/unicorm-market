use super::*;
use crate::LatencyReadiness;

#[test]
fn canonical_revision_survives_full_derived_queues() {
    let mut coordinator =
        Coordinator::with_queues(CoordinatorConfig::with_queue_capacities(0, 0, 0, 16));
    assert_eq!(
        coordinator.accept_event(&NormalizedEvent::new(1, 1, 100, 101, "feed")),
        Ok(IngressOutcome::CanonicalOnly)
    );
    assert_eq!(coordinator.snapshot().canonical_revision, 1);
    assert_eq!(coordinator.snapshot().publication_queue.drops, 1);
    assert_eq!(coordinator.snapshot().persistence_queue.drops, 1);
    assert_eq!(coordinator.snapshot().diagnostics_queue.drops, 1);
}

#[test]
fn stale_and_invalid_events_fail_before_mutating_canonical_state() {
    let mut coordinator = Coordinator::new(CoordinatorConfig {
        publication_capacity: 2,
    });
    coordinator
        .accept_event(&NormalizedEvent::new(1, 2, 100, 110, "feed"))
        .expect("first event");
    assert_eq!(
        coordinator.accept_event(&NormalizedEvent::new(2, 1, 100, 110, "feed")),
        Err(FailureCode::Stale)
    );
    assert_eq!(
        coordinator.accept_event(&NormalizedEvent::new(3, 3, 120, 110, "feed")),
        Err(FailureCode::InvalidConfiguration)
    );
    assert_eq!(coordinator.snapshot().canonical_revision, 2);
}

#[test]
fn canonical_deadline_misses_are_counted_without_rejecting_the_event() {
    let mut config = CoordinatorConfig::with_queue_capacities(2, 2, 2, 16);
    config.canonical_deadline_us = 5;
    let mut coordinator = Coordinator::with_queues(config);
    assert_eq!(
        coordinator.accept_event(&NormalizedEvent::new(1, 1, 100, 110, "feed")),
        Ok(IngressOutcome::Published)
    );
    assert_eq!(coordinator.snapshot().deadline_misses, 1);
    assert_eq!(coordinator.snapshot().canonical_revision, 1);
}

#[test]
fn source_receive_canonical_and_end_to_end_latency_are_not_aliased() {
    let mut coordinator =
        Coordinator::with_queues(CoordinatorConfig::with_queue_capacities(2, 2, 2, 16));
    coordinator
        .accept_event(&NormalizedEvent::with_source_time(
            1, 1, 1_000, 1_125, 1_150, "feed",
        ))
        .expect("event");
    let snapshot = coordinator.snapshot();
    assert_eq!(snapshot.source_receive_latency.current_us, Some(125));
    assert_eq!(snapshot.canonical_processing_latency.current_us, Some(25));
    assert_eq!(snapshot.end_to_end_latency.current_us, Some(150));
}

#[test]
fn source_clock_skew_does_not_hide_local_canonical_latency() {
    let mut coordinator =
        Coordinator::with_queues(CoordinatorConfig::with_queue_capacities(2, 2, 2, 16));
    coordinator
        .accept_event(&NormalizedEvent::with_source_time(
            1, 1, 1_200, 1_125, 1_150, "feed",
        ))
        .expect("local clock order remains valid");
    let snapshot = coordinator.snapshot();
    assert_eq!(
        snapshot.source_receive_latency.readiness,
        LatencyReadiness::ClockSkew
    );
    assert_eq!(snapshot.source_receive_latency.current_us, None);
    assert_eq!(
        snapshot.end_to_end_latency.readiness,
        LatencyReadiness::ClockSkew
    );
    assert_eq!(snapshot.end_to_end_latency.current_us, None);
    assert_eq!(snapshot.canonical_processing_latency.current_us, Some(25));
}
