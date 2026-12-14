#![cfg(test)]
use crate::{BestQuote, Direction, OfiSignal, OfiWindow, RollingScale, ofi_increment};
use v2_operation_settings::OfiSettings;

const S: u64 = 1_000_000;

fn quote(bid: f64, bid_q: f64, ask: f64, ask_q: f64) -> BestQuote {
    BestQuote {
        bid_price: bid,
        bid_quantity: bid_q,
        ask_price: ask,
        ask_quantity: ask_q,
    }
}

#[test]
fn increment_follows_the_cont_kukanov_stoikov_cases() {
    let base = quote(100.0, 5.0, 101.0, 4.0);
    // Same prices: the change of each queue, bid minus ask.
    assert_eq!(ofi_increment(&base, &quote(100.0, 7.0, 101.0, 3.0)), 3.0);
    // Bid improves: the whole new bid queue is new demand.
    assert_eq!(ofi_increment(&base, &quote(100.5, 2.0, 101.0, 4.0)), 2.0);
    // Bid retreats: the whole previous bid queue left.
    assert_eq!(ofi_increment(&base, &quote(99.5, 9.0, 101.0, 4.0)), -5.0);
    // Ask improves (moves down): the whole new ask queue is new supply.
    assert_eq!(ofi_increment(&base, &quote(100.0, 5.0, 100.5, 6.0)), -6.0);
    // Ask retreats (moves up): the whole previous ask queue was consumed.
    assert_eq!(ofi_increment(&base, &quote(100.0, 5.0, 101.5, 1.0)), 4.0);
}

#[test]
fn window_needs_a_full_span_and_forgets_old_events() {
    let mut window = OfiWindow::new(5 * S);
    window.push(0, quote(100.0, 5.0, 101.0, 5.0));
    window.push(S, quote(100.0, 8.0, 101.0, 5.0));
    assert_eq!(window.flow(4 * S), None, "less than one window observed");
    assert_eq!(window.flow(5 * S), Some(3.0));
    // Mean best depth of the only event in the window: (8 + 5) / 2.
    assert_eq!(window.normalized(5 * S), Some(3.0 / 6.5));
    assert_eq!(
        window.flow(6 * S + 1),
        Some(0.0),
        "the event left the window"
    );
    assert_eq!(window.normalized(6 * S + 1), Some(0.0));
}

#[test]
fn reset_discards_the_previous_quote_and_the_span() {
    let mut window = OfiWindow::new(S);
    window.push(0, quote(100.0, 5.0, 101.0, 5.0));
    window.push(S, quote(100.0, 9.0, 101.0, 5.0));
    window.reset();
    // The first quote after a reset is a reference, never a flow.
    window.push(2 * S, quote(100.0, 1.0, 101.0, 5.0));
    assert_eq!(window.flow(2 * S + 1), None);
    assert_eq!(window.flow(3 * S), Some(0.0));
}

#[test]
fn rolling_scale_reports_rms_only_with_enough_samples() {
    let mut scale = RollingScale::new(S, 4, 3);
    scale.offer(0, 3.0);
    scale.offer(S / 2, 100.0); // inside the same second: ignored
    scale.offer(S, -4.0);
    assert_eq!(scale.rms(), None);
    scale.offer(2 * S, 0.0);
    let expected = ((9.0 + 16.0) / 3.0_f64).sqrt();
    assert!((scale.rms().unwrap() - expected).abs() < 1e-12);
    for step in 3..10 {
        scale.offer(step * S, 0.0);
    }
    assert_eq!(scale.rms(), None, "a flat window has no scale");
}

#[test]
fn signal_fires_only_on_an_unusual_flow_confirmed_by_the_fast_window() {
    let mut signal = OfiSignal::new(&OfiSettings::default());
    let mut bid_q = 50.0;
    let mut now = 0;
    // Ten minutes of small alternating flow builds the scale.
    for step in 0..600 {
        now = step * S;
        bid_q += if step % 2 == 0 { 0.5 } else { -0.5 };
        signal.push(now, quote(100.0, bid_q, 101.0, 50.0));
        if let Some(reading) = signal.evaluate(now) {
            assert_eq!(
                reading.direction(&OfiSettings::default()),
                None,
                "ordinary flow at {step}"
            );
        }
    }
    // A burst of bid demand far above the usual flow.
    now += S / 2;
    signal.push(now, quote(100.0, bid_q + 40.0, 101.0, 50.0));
    let reading = signal.evaluate(now).unwrap();
    assert!(reading.z > 2.5, "z = {}", reading.z);
    assert_eq!(
        reading.direction(&OfiSettings::default()),
        Some(Direction::Up)
    );
    // Six seconds later the burst left both windows.
    assert_eq!(
        signal
            .evaluate(now + 6 * S)
            .unwrap()
            .direction(&OfiSettings::default()),
        None
    );
}
