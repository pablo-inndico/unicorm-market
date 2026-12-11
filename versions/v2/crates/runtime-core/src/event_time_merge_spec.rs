//! Depth and trades arrive on separate sockets. A decision that mixes them
//! must see them on one clock: the exchange event time.
use crate::{
    EventTimeMerge, MarketEvent, MergeConfigError,
    event_time::spec::{depth, snapshot, trade},
};

const DEPTH: usize = 0;
const TRADES: usize = 1;
const HOLD_US: u64 = 500_000;

fn merge() -> EventTimeMerge {
    EventTimeMerge::new(2, HOLD_US, 64).expect("valid merge")
}

fn drain(merge: &mut EventTimeMerge) -> Vec<(u64, bool)> {
    let mut released = Vec::new();
    while let Some(item) = merge.pop_ready() {
        released.push((item.event.exchange_time_us(), item.late));
    }
    released
}

#[test]
fn events_of_two_lanes_are_released_in_exchange_time_order() {
    let mut merge = merge();
    merge.push(DEPTH, depth(1_000, 1));
    merge.push(DEPTH, depth(3_000, 2));
    assert!(merge.pop_ready().is_none(), "trades may still be earlier");

    merge.push(TRADES, trade(2_000, 1));
    assert_eq!(drain(&mut merge), vec![(1_000, false), (2_000, false)]);

    merge.push(TRADES, trade(4_000, 2));
    assert_eq!(drain(&mut merge), vec![(3_000, false)]);
    assert_eq!(merge.held(), 1);
}

#[test]
fn a_quiet_lane_holds_events_no_longer_than_the_configured_bound() {
    let mut merge = merge();
    merge.push(DEPTH, depth(1_000, 1));
    merge.push(DEPTH, depth(1_000 + HOLD_US - 1, 2));
    assert!(merge.pop_ready().is_none());

    merge.push(DEPTH, depth(1_000 + HOLD_US, 3));
    assert_eq!(drain(&mut merge), vec![(1_000, false)]);
}

#[test]
fn an_event_older_than_one_already_released_is_flagged_late_never_dropped() {
    let mut merge = merge();
    merge.push(DEPTH, depth(1_000, 1));
    merge.push(DEPTH, depth(1_000 + HOLD_US, 2));
    assert_eq!(drain(&mut merge), vec![(1_000, false)]);

    merge.push(TRADES, trade(500, 1));
    assert_eq!(drain(&mut merge), vec![(500, true)]);
    assert_eq!(merge.late_events(), 1);
}

#[test]
fn order_inside_one_lane_is_never_changed() {
    let mut merge = merge();
    // A REST snapshot can carry a later (or no) exchange time than the
    // buffered deltas that follow it; the lane order still wins.
    merge.push(DEPTH, snapshot(9_000, 100));
    merge.push(DEPTH, depth(8_000, 101));
    merge.push(DEPTH, depth(8_500, 102));
    merge.push(TRADES, trade(20_000, 1));

    let ids: Vec<u64> = std::iter::from_fn(|| merge.pop_ready())
        .map(|item| match item.event {
            MarketEvent::DepthSnapshot(value) => value.last_update_id,
            MarketEvent::Depth(value) => value.final_update_id,
            _ => 0,
        })
        .collect();
    assert_eq!(ids, vec![100, 101, 102]);
    assert_eq!(merge.late_events(), 0);
}

#[test]
fn equal_times_keep_arrival_order_and_a_full_buffer_releases_the_oldest() {
    let mut merge = EventTimeMerge::new(2, HOLD_US, 2).expect("valid merge");
    merge.push(DEPTH, depth(1_000, 1));
    merge.push(DEPTH, depth(1_000, 2));
    assert!(merge.pop_ready().is_none());

    merge.push(DEPTH, depth(1_000, 3));
    let first = merge
        .pop_ready()
        .expect("over capacity releases the oldest");
    assert!(matches!(first.event, MarketEvent::Depth(value) if value.final_update_id == 1));
    assert!(merge.pop_ready().is_none(), "back within capacity");
    assert_eq!(merge.forced_releases(), 1);
    assert_eq!(merge.pop_oldest().map(|item| item.late), Some(false));
}

#[test]
fn an_unusable_configuration_or_lane_is_rejected() {
    assert_eq!(
        EventTimeMerge::new(0, HOLD_US, 8).err(),
        Some(MergeConfigError::NoLanes)
    );
    assert_eq!(
        EventTimeMerge::new(2, 0, 8).err(),
        Some(MergeConfigError::ZeroHold)
    );
    assert_eq!(
        EventTimeMerge::new(2, HOLD_US, 0).err(),
        Some(MergeConfigError::ZeroCapacity)
    );
}

#[test]
#[should_panic(expected = "unknown merge lane")]
fn pushing_to_an_unknown_lane_is_a_programming_error() {
    merge().push(2, depth(1, 1));
}
