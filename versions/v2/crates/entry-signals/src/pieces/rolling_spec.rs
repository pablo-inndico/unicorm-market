//! Rolling state changes only when an event is pushed at the edge; a
//! decision reads a frozen copy that later events cannot change.
use super::Rolling;

#[test]
fn it_keeps_the_newest_items_up_to_its_capacity_oldest_first() {
    let mut window = Rolling::new(3).unwrap();
    for item in 1..=5 {
        window.push(item);
    }
    assert_eq!(window.snapshot(), vec![3, 4, 5]);
    assert_eq!(window.len(), 3);
}

#[test]
fn a_snapshot_is_frozen_against_later_events() {
    let mut window = Rolling::new(2).unwrap();
    window.push(1);
    let frozen = window.snapshot();
    window.push(2);
    window.push(3);
    assert_eq!(frozen, vec![1]);
    assert_eq!(window.snapshot(), vec![2, 3]);
}

#[test]
fn the_peak_forgets_values_that_left_the_window() {
    let mut depth = Rolling::new(3).unwrap();
    assert_eq!(depth.peak(), None);
    for value in [9.0, 4.0, 6.0] {
        depth.push(value);
    }
    assert_eq!(depth.peak(), Some(9.0));
    depth.push(5.0);
    assert_eq!(depth.peak(), Some(6.0));
}

#[test]
fn a_window_without_capacity_does_not_exist() {
    assert!(Rolling::<u8>::new(0).is_none());
}
