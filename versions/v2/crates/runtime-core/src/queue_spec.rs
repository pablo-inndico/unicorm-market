use super::*;

#[test]
fn bounded_queue_coalesces_latest_value_without_growing() {
    let mut queue = BoundedQueue::new(2);
    assert_eq!(queue.push_at(1, true, 10), QueueOutcome::Enqueued);
    assert_eq!(queue.push_at(2, true, 20), QueueOutcome::Enqueued);
    assert_eq!(queue.push_at(3, true, 21), QueueOutcome::Coalesced);
    let snapshot = queue.snapshot();
    assert_eq!(snapshot.depth, 2);
    assert_eq!(snapshot.high_water_mark, 2);
    assert_eq!(snapshot.coalesced, 1);
    assert_eq!(snapshot.drops, 0);
    assert_eq!(snapshot.oldest_age_us, 1);
}

#[test]
fn bounded_queue_drops_when_full_without_coalescing() {
    let mut queue = BoundedQueue::new(1);
    assert_eq!(queue.push_at(1, false, 10), QueueOutcome::Enqueued);
    assert_eq!(queue.push_at(2, false, 20), QueueOutcome::Dropped);
    assert_eq!(queue.snapshot().drops, 1);
}
