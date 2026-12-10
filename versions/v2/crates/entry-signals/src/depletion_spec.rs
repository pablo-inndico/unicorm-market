#![cfg(test)]
use crate::{BestQuote, Direction, QueueDepletion};
use v2_operation_settings::DepletionSettings;

fn quote(bid: f64, bid_q: f64, ask: f64, ask_q: f64) -> BestQuote {
    BestQuote {
        bid_price: bid,
        bid_quantity: bid_q,
        ask_price: ask,
        ask_quantity: ask_q,
    }
}

#[test]
fn no_reading_before_the_first_quote_or_after_a_reset() {
    let mut depletion = QueueDepletion::default();
    assert_eq!(depletion.reading(), None);
    depletion.push(quote(100.0, 5.0, 101.0, 5.0));
    assert!(depletion.reading().is_some());
    depletion.reset();
    assert_eq!(depletion.reading(), None);
}

#[test]
fn depletion_is_measured_against_the_peak_at_the_same_best_price() {
    let mut depletion = QueueDepletion::default();
    depletion.push(quote(100.0, 10.0, 101.0, 4.0));
    depletion.push(quote(100.0, 10.0, 101.0, 20.0));
    depletion.push(quote(100.0, 10.0, 101.0, 2.0));
    let reading = depletion.reading().unwrap();
    assert!((reading.ask_depletion - 0.9).abs() < 1e-12);
    assert_eq!(reading.bid_depletion, 0.0);
    assert!((reading.imbalance - 8.0 / 12.0).abs() < 1e-12);
    assert_eq!(
        reading.direction(&DepletionSettings::default()),
        Some(Direction::Up)
    );
}

#[test]
fn a_new_best_price_starts_a_new_episode() {
    let mut depletion = QueueDepletion::default();
    depletion.push(quote(100.0, 10.0, 101.0, 20.0));
    depletion.push(quote(100.0, 10.0, 101.5, 2.0));
    let reading = depletion.reading().unwrap();
    assert_eq!(
        reading.ask_depletion, 0.0,
        "2.0 is the peak of the new level"
    );
    assert_eq!(reading.direction(&DepletionSettings::default()), None);
}

#[test]
fn an_exhausted_bid_with_a_full_ask_points_down() {
    let mut depletion = QueueDepletion::default();
    depletion.push(quote(100.0, 30.0, 101.0, 12.0));
    depletion.push(quote(100.0, 3.0, 101.0, 12.0));
    assert_eq!(
        depletion
            .reading()
            .unwrap()
            .direction(&DepletionSettings::default()),
        Some(Direction::Down)
    );
}

#[test]
fn both_queues_draining_is_not_a_direction() {
    let mut depletion = QueueDepletion::default();
    depletion.push(quote(100.0, 30.0, 101.0, 30.0));
    depletion.push(quote(100.0, 12.0, 101.0, 2.0));
    // The ask is exhausted, but the bid lost 60 % of its own peak.
    assert_eq!(
        depletion
            .reading()
            .unwrap()
            .direction(&DepletionSettings::default()),
        None
    );
}
