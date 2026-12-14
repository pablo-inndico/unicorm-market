#![cfg(test)]
use crate::{OperationCandidate, OperationSettingsError};

fn rejected(text: &str) -> Option<OperationSettingsError> {
    OperationCandidate::parse(text).unwrap().validate().err()
}

fn out_of_range(key: &str) -> Option<OperationSettingsError> {
    Some(OperationSettingsError::OutOfRange(key.to_owned()))
}

#[test]
fn intake_defaults_are_valid_and_stated_in_microseconds() {
    let candidate = OperationCandidate::default();
    assert_eq!(candidate.validate(), Ok(()));
    let intake = candidate.intake;
    assert_eq!(intake.depth_silence_us, 5_000_000);
    assert_eq!(intake.trades_silence_us, 30_000_000);
    assert_eq!(intake.mark_price_silence_us, 10_000_000);
    assert_eq!(intake.book_stale_after_us, 3_000_000);
    assert_eq!(intake.merge_max_hold_us, 250_000);
    assert_eq!(intake.merge_capacity, 4_096);
}

#[test]
fn intake_keys_are_read_rendered_and_fingerprinted() {
    let candidate = OperationCandidate::parse("intake.trades_silence_us = 45000000").unwrap();
    assert_eq!(candidate.intake.trades_silence_us, 45_000_000);
    assert!(
        candidate
            .render()
            .contains("intake.trades_silence_us = 45000000")
    );
    assert_eq!(
        OperationCandidate::parse(&candidate.render()),
        Ok(candidate)
    );
    assert_ne!(
        candidate.fingerprint(),
        OperationCandidate::default().fingerprint()
    );
}

#[test]
fn a_stream_that_may_be_quiet_is_switched_off_with_zero_but_depth_never_is() {
    let quiet =
        OperationCandidate::parse("intake.trades_silence_us = 0\nintake.mark_price_silence_us = 0")
            .unwrap();
    assert_eq!(quiet.validate(), Ok(()));
    assert_eq!(quiet.intake.trades_silence(), None);
    assert_eq!(quiet.intake.mark_price_silence(), None);
    assert_eq!(
        OperationCandidate::default().intake.trades_silence(),
        Some(30_000_000)
    );
    assert_eq!(
        rejected("intake.depth_silence_us = 0"),
        out_of_range("intake.depth_silence_us")
    );
}

#[test]
fn intake_limits_have_floors_and_ceilings_no_file_can_move() {
    for (text, key) in [
        (
            "intake.depth_silence_us = 999999",
            "intake.depth_silence_us",
        ),
        (
            "intake.depth_silence_us = 60000001",
            "intake.depth_silence_us",
        ),
        (
            "intake.trades_silence_us = 999999",
            "intake.trades_silence_us",
        ),
        (
            "intake.mark_price_silence_us = 1999999",
            "intake.mark_price_silence_us",
        ),
        (
            "intake.book_stale_after_us = 499999",
            "intake.book_stale_after_us",
        ),
        (
            "intake.book_stale_after_us = 60000001",
            "intake.book_stale_after_us",
        ),
        ("intake.merge_max_hold_us = 0", "intake.merge_max_hold_us"),
        (
            "intake.merge_max_hold_us = 5000001",
            "intake.merge_max_hold_us",
        ),
        ("intake.merge_capacity = 15", "intake.merge_capacity"),
        ("intake.merge_capacity = 4097", "intake.merge_capacity"),
    ] {
        assert_eq!(rejected(text), out_of_range(key), "{text}");
    }
}

#[test]
fn a_book_may_not_be_trusted_longer_than_the_depth_stream_may_be_silent() {
    assert_eq!(
        rejected("intake.depth_silence_us = 2000000\nintake.book_stale_after_us = 2000001"),
        out_of_range("intake.book_stale_after_us")
    );
}
