#![cfg(test)]
//! The scoreboard measures a stream of recorded decisions against the
//! later price and against a control that only follows the clock.
use std::sync::Arc;

use v2_operation_settings::{OperationCandidate, OperationSnapshot};

use crate::{Direction, PricePoint, RecordedDecision, Scorecard, control_side, score};

const MINUTE_US: u64 = 60_000_000;

fn settings() -> Arc<OperationSnapshot> {
    OperationCandidate::default().accept(1).unwrap()
}

/// One price per minute for `minutes`, each `step_bps(t)` from the last.
fn path(minutes: u64, step_bps: impl Fn(u64) -> f64) -> Vec<PricePoint> {
    let mut price = 100.0;
    (0..minutes)
        .map(|t| {
            if t > 0 {
                price *= 1.0 + step_bps(t) / 10_000.0;
            }
            PricePoint {
                at_us: t * MINUTE_US,
                price,
            }
        })
        .collect()
}

/// One decision per minute over the first `count` minutes of `path`.
fn decisions(
    path: &[PricePoint],
    count: usize,
    side: impl Fn(u64) -> Option<Direction>,
) -> Vec<RecordedDecision> {
    path.iter()
        .take(count)
        .map(|point| RecordedDecision {
            at_us: point.at_us,
            reference_price: point.price,
            side: side(point.at_us),
        })
        .collect()
}

fn card(path: &[PricePoint], decisions: &[RecordedDecision]) -> Scorecard {
    score(decisions, path, &settings())
}

fn near(actual: f64, expected: f64, tolerance: f64) {
    assert!(
        (actual - expected).abs() < tolerance,
        "{actual} != {expected}"
    );
}

/// A deterministic stream of signs with no memory (SplitMix64 finalizer).
fn coin(t: u64) -> f64 {
    let mut z = (t + 1).wrapping_mul(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    if (z ^ (z >> 31)) & 1 == 0 { 1.0 } else { -1.0 }
}

#[test]
fn the_control_alternates_side_with_the_clock() {
    assert_eq!(control_side(0, MINUTE_US), Direction::Up);
    assert_eq!(control_side(MINUTE_US - 1, MINUTE_US), Direction::Up);
    assert_eq!(control_side(MINUTE_US, MINUTE_US), Direction::Down);
    assert_eq!(control_side(2 * MINUTE_US, MINUTE_US), Direction::Up);
}

#[test]
fn following_a_pure_trend_hits_every_time_and_earns_the_trend() {
    let rising = path(140, |_| 1.0);
    let card = card(&rising, &decisions(&rising, 100, |_| Some(Direction::Up)));
    for (score, minutes) in card.piece().iter().zip([5.0, 10.0, 20.0]) {
        assert_eq!(score.samples(), 100);
        assert_eq!(score.hit_rate(), Some(1.0));
        near(score.mean_signed_bps().unwrap(), minutes, 0.02);
        near(score.standard_error_bps().unwrap(), 0.0, 1e-6);
    }
    assert_eq!(
        card.horizons_us(),
        [5 * MINUTE_US, 10 * MINUTE_US, 20 * MINUTE_US]
    );
    // The control is long half of the time and short the other half.
    near(card.control()[0].mean_signed_bps().unwrap(), 0.0, 1e-6);
    near(card.advantage_bps()[0].unwrap(), 5.0, 0.02);
}

#[test]
fn the_mirrored_series_with_mirrored_decisions_scores_the_same() {
    let rising = path(140, |_| 1.0);
    let falling: Vec<PricePoint> = rising
        .iter()
        .map(|p| PricePoint {
            at_us: p.at_us,
            price: 10_000.0 / p.price,
        })
        .collect();
    let long = card(&rising, &decisions(&rising, 100, |_| Some(Direction::Up)));
    let short = card(
        &falling,
        &decisions(&falling, 100, |_| Some(Direction::Down)),
    );
    for (a, b) in long.piece().iter().zip(short.piece()) {
        assert_eq!(a.hit_rate(), b.hit_rate());
        near(
            a.mean_signed_bps().unwrap(),
            b.mean_signed_bps().unwrap(),
            0.05,
        );
    }
    let wrong = card(&falling, &decisions(&falling, 100, |_| Some(Direction::Up)));
    assert_eq!(wrong.piece()[0].hit_rate(), Some(0.0));
}

#[test]
fn on_pure_noise_no_side_earns_more_than_its_standard_error_explains() {
    let noise = path(2_100, |t| 2.0 * coin(t));
    let card = card(&noise, &decisions(&noise, 2_000, |_| Some(Direction::Up)));
    for score in card.piece() {
        let (mean, error) = (
            score.mean_signed_bps().unwrap(),
            score.standard_error_bps().unwrap(),
        );
        assert!(error > 0.0 && mean.abs() < 4.0 * error, "{mean} {error}");
        // Overlapping windows of one walk drift; the hit rate only has to
        // stay away from certainty.
        near(score.hit_rate().unwrap(), 0.5, 0.3);
    }
}

#[test]
fn a_piece_equal_to_the_control_scores_no_advantage() {
    let noise = path(600, |t| 2.0 * coin(t));
    let same = decisions(&noise, 500, |at_us| Some(control_side(at_us, MINUTE_US)));
    let card = card(&noise, &same);
    for (advantage, (piece, control)) in card
        .advantage_bps()
        .iter()
        .zip(card.piece().iter().zip(card.control()))
    {
        assert_eq!(*advantage, Some(0.0));
        assert_eq!(piece, control);
    }
}

#[test]
fn no_trade_and_decisions_the_path_cannot_answer_are_not_scored() {
    let rising = path(30, |_| 1.0);
    let mixed = decisions(&rising, 30, |at_us| {
        (at_us < 10 * MINUTE_US).then_some(Direction::Up)
    });
    let card = card(&rising, &mixed);
    // Ten sided decisions; the path ends at minute 29.
    assert_eq!(card.piece()[0].samples(), 10);
    assert_eq!(card.piece()[2].samples(), 10);
    let late = decisions(&rising, 30, |_| Some(Direction::Up));
    assert_eq!(score(&late, &rising, &settings()).piece()[2].samples(), 10);
    let none = score(&[], &rising, &settings());
    assert_eq!(none.piece()[0].samples(), 0);
    assert_eq!(none.piece()[0].hit_rate(), None);
    assert_eq!(none.advantage_bps()[0], None);
}

#[test]
fn the_card_is_deterministic_and_carries_the_settings_fingerprint() {
    let noise = path(300, |t| 2.0 * coin(t));
    let recorded = decisions(&noise, 200, |at_us| {
        Some(control_side(at_us, 3 * MINUTE_US))
    });
    assert_eq!(card(&noise, &recorded), card(&noise, &recorded));
    assert_eq!(
        card(&noise, &recorded).settings_fingerprint(),
        settings().fingerprint()
    );
}
