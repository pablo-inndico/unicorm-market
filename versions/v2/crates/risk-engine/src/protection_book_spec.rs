#![cfg(test)]
use crate::{ProtectionBook, ProtectionCommand, is_confirmed_for};
use v2_risk_contracts::{ProtectionEvent as E, ProtectionState as S, TriggerPriceKind};

const KIND: TriggerPriceKind = TriggerPriceKind::MarkPrice;
fn ack(price: f64, at_us: u64) -> E {
    E::Acknowledged {
        trigger_price: price,
        covered_quantity: 0.030,
        trigger_kind: KIND,
        at_us,
    }
}
fn protected() -> ProtectionBook {
    let mut book = ProtectionBook::new();
    assert_eq!(
        book.apply(E::Requested { at_us: 10 }),
        Ok(ProtectionCommand::None)
    );
    assert_eq!(book.apply(ack(99_840.0, 20)), Ok(ProtectionCommand::None));
    book
}
fn trigger_price(book: &ProtectionBook) -> f64 {
    match book.effective() {
        S::Confirmed { trigger_price, .. } => trigger_price,
        other => panic!("not confirmed: {other:?}"),
    }
}

#[test]
fn protection_replacement_never_leaves_gap() {
    let mut book = protected();
    // Move the stop to break-even: every intermediate state stays confirmed.
    let steps = [
        (
            E::ReplacementRequested { at_us: 30 },
            ProtectionCommand::None,
            99_840.0,
        ),
        (
            ack(100_012.0, 40),
            ProtectionCommand::CancelSuperseded,
            100_012.0,
        ),
    ];
    for (event, command, resting_price) in steps {
        assert_eq!(book.apply(event), Ok(command));
        assert!(
            is_confirmed_for(&book.effective(), 0.030),
            "gap after {event:?}"
        );
        assert_eq!(trigger_price(&book), resting_price);
    }
    assert_eq!(book.replacement(), None);
}

#[test]
fn rejected_replacement_keeps_the_previous_stop_confirmed() {
    let mut book = protected();
    book.apply(E::ReplacementRequested { at_us: 30 }).unwrap();
    assert_eq!(
        book.replacement(),
        Some(S::Pending {
            requested_at_us: 30
        })
    );
    assert_eq!(book.apply(E::Rejected), Ok(ProtectionCommand::None));
    assert_eq!(trigger_price(&book), 99_840.0);
    assert_eq!(book.replacement(), None);
}

#[test]
fn silent_replacement_keeps_the_previous_stop_and_is_cancelled() {
    let mut book = protected();
    book.apply(E::ReplacementRequested { at_us: 30 }).unwrap();
    assert_eq!(
        book.apply(E::AcknowledgementTimedOut { at_us: 90 }),
        Ok(ProtectionCommand::CancelReplacement)
    );
    assert_eq!(trigger_price(&book), 99_840.0);
    assert_eq!(book.replacement(), None);
}

#[test]
fn resting_stop_firing_during_replacement_cancels_the_replacement() {
    let mut book = protected();
    book.apply(E::ReplacementRequested { at_us: 30 }).unwrap();
    assert_eq!(
        book.apply(E::Triggered),
        Ok(ProtectionCommand::CancelReplacement)
    );
    assert_eq!(book.effective(), S::Triggered);
    assert_eq!(book.replacement(), None);
}

#[test]
fn second_replacement_while_one_is_in_flight_is_illegal_and_changes_nothing() {
    let mut book = protected();
    book.apply(E::ReplacementRequested { at_us: 30 }).unwrap();
    let before = book;
    assert!(book.apply(E::ReplacementRequested { at_us: 31 }).is_err());
    assert_eq!(book, before);
}

#[test]
fn without_a_replacement_the_book_follows_the_plain_state_machine() {
    let mut book = ProtectionBook::new();
    assert!(book.apply(ack(1.0, 1)).is_err(), "nothing was requested");
    assert_eq!(book, ProtectionBook::new());
    book.apply(E::Requested { at_us: 10 }).unwrap();
    assert_eq!(book.apply(E::Rejected), Ok(ProtectionCommand::None));
    assert_eq!(book.effective(), S::Rejected);
    let mut lost = protected();
    lost.apply(E::VerificationLost { at_us: 50 }).unwrap();
    assert_eq!(lost.effective(), S::Unknown { since_us: 50 });
    assert!(lost.apply(E::ReplacementRequested { at_us: 60 }).is_err());
}
