//! Scorecards as text.
use v2_entry_signals::{Direction, PricePoint, RecordedDecision, score};
use v2_operation_settings::OperationCandidate;

use crate::score_lines;

#[test]
fn a_scorecard_reads_one_line_per_horizon_with_the_control_beside_it() {
    let keys = OperationCandidate::default().accept(1).unwrap();
    const T0: u64 = 1_796_774_400_000_000;
    const MINUTE: u64 = 60_000_000;
    // The price rises one basis point a minute and every decision is up.
    let at = |minute: u64| T0 + minute * MINUTE;
    let price = |minute: u64| 100.0 * (1.0 + minute as f64 / 10_000.0);
    let decisions: Vec<RecordedDecision> = (0..40)
        .map(|minute| RecordedDecision {
            at_us: at(minute),
            side: Some(Direction::Up),
            reference_price: price(minute),
        })
        .collect();
    let path: Vec<PricePoint> = (0..40)
        .map(|minute| PricePoint {
            at_us: at(minute),
            price: price(minute),
        })
        .collect();
    let card = score(&decisions, &path, &keys);
    let text = score_lines("fusion", &card);
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines.len(), 3, "{text}");
    let first = card.piece()[0];
    assert!(first.samples() > 0);
    let minutes = card.horizons_us()[0] / MINUTE;
    let head = format!("fusion  {minutes}m  n={} hit=100.0%", first.samples());
    assert!(lines[0].starts_with(&head), "{text}");
    assert!(lines[0].contains("| control n="), "{text}");
}
