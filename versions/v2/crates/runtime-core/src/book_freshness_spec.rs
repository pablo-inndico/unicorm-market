//! A book that stopped updating is not a valid book, whatever it last said.
use crate::{BookValidity, MarketStateSnapshot, book_validity_at};

const STALE_AFTER_US: u64 = 3_000_000;

fn snapshot(validity: BookValidity, last_receive_time_us: u64) -> MarketStateSnapshot {
    MarketStateSnapshot {
        validity,
        last_receive_time_us,
        ..MarketStateSnapshot::default()
    }
}

#[test]
fn a_valid_book_is_stale_once_its_last_update_is_older_than_the_bound() {
    let book = snapshot(BookValidity::Valid, 10_000_000);
    assert_eq!(
        book_validity_at(&book, 10_000_000 + STALE_AFTER_US, STALE_AFTER_US),
        BookValidity::Valid
    );
    assert_eq!(
        book_validity_at(&book, 10_000_001 + STALE_AFTER_US, STALE_AFTER_US),
        BookValidity::Stale
    );
}

#[test]
fn a_reading_before_the_last_update_is_not_stale() {
    let book = snapshot(BookValidity::Valid, 10_000_000);
    assert_eq!(
        book_validity_at(&book, 9_000_000, STALE_AFTER_US),
        BookValidity::Valid
    );
}

#[test]
fn a_book_that_is_not_valid_keeps_its_own_reason() {
    for validity in [
        BookValidity::Unavailable,
        BookValidity::GapDetected,
        BookValidity::Stale,
    ] {
        let book = snapshot(validity, 1);
        assert_eq!(book_validity_at(&book, u64::MAX, STALE_AFTER_US), validity);
    }
}

#[test]
fn a_valid_book_that_never_received_an_update_is_stale() {
    let book = snapshot(BookValidity::Valid, 0);
    assert_eq!(
        book_validity_at(&book, 10_000_000, STALE_AFTER_US),
        BookValidity::Stale
    );
}
