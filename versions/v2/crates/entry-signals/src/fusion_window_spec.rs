#![cfg(test)]
//! A piece speaks for a slow role only when it observed that much history.
use std::sync::Arc;

use v2_operation_settings::{OperationCandidate, OperationSnapshot};

use crate::{
    DecisionInstant, Direction, Evidence, EvidenceDescriptor, EvidenceFamily, FusedOutcome,
    HorizonRole, NoTrade, Strength, fuse,
};

const NOW_US: u64 = 1_700_000_000_000_000;
const MINUTE_US: u64 = 60_000_000;

fn settings(text: &str) -> Arc<OperationSnapshot> {
    OperationCandidate::parse(text).unwrap().accept(1).unwrap()
}

/// A vote of `family` for `role` that observed `window_us`, taken under
/// the settings written as `text`.
fn vote(
    text: &str,
    family: EvidenceFamily,
    role: HorizonRole,
    signed: f64,
    window_us: u64,
) -> Evidence {
    let descriptor = EvidenceDescriptor::new("probe", family, role, 10_000_000)
        .unwrap()
        .observing(window_us);
    let direction = if signed > 0.0 {
        Direction::Up
    } else {
        Direction::Down
    };
    let strength = Strength::new(signed.abs()).unwrap();
    let fingerprint = settings(text).fingerprint();
    Evidence::vote(descriptor, direction, strength, NOW_US, fingerprint).unwrap()
}

fn outcome(text: &str, evidence: &[Evidence]) -> FusedOutcome {
    let settings = settings(text);
    let instant = DecisionInstant::new(NOW_US, settings.fingerprint());
    fuse(evidence, instant, &settings).outcome()
}

/// Thesis over `thesis` minutes, context over each of `context` minutes,
/// and short risk and timing votes, all up, under the default settings.
fn evidence(thesis: u64, context: &[u64]) -> Vec<Evidence> {
    let context: Vec<(u64, f64)> = context.iter().map(|minutes| (*minutes, 0.4)).collect();
    sided("", thesis, &context)
}

/// As `evidence`, under `text`, each context vote with its signed strength.
fn sided(text: &str, thesis: u64, context: &[(u64, f64)]) -> Vec<Evidence> {
    use EvidenceFamily::{Liquidity, OrderFlow, Structure};
    let mut all = vec![
        vote(
            text,
            OrderFlow,
            HorizonRole::Thesis,
            0.6,
            thesis * MINUTE_US,
        ),
        vote(text, OrderFlow, HorizonRole::Risk, 0.5, 30_000_000),
        vote(text, Liquidity, HorizonRole::Timing, 0.8, 1_000_000),
    ];
    for (minutes, signed) in context {
        let window_us = minutes * MINUTE_US;
        all.push(vote(
            text,
            Structure,
            HorizonRole::Context,
            *signed,
            window_us,
        ));
    }
    all
}

#[test]
fn a_vote_counts_for_the_thesis_or_the_context_only_over_a_window_that_long() {
    let no_trade = |reason| FusedOutcome::NoTrade(reason);
    // The thesis rung is ten minutes and the shortest context rung twenty.
    assert!(matches!(
        outcome("", &evidence(10, &[20, 40])),
        FusedOutcome::Trade { .. }
    ));
    assert_eq!(
        outcome("", &evidence(9, &[20, 40])),
        no_trade(NoTrade::NoThesis)
    );
    assert_eq!(
        outcome("", &evidence(3, &[20, 40])),
        no_trade(NoTrade::NoThesis)
    );
    assert_eq!(
        outcome("", &evidence(10, &[19, 3])),
        no_trade(NoTrade::NoContext)
    );
    // A vote that declares no window observed none.
    assert_eq!(
        outcome("", &evidence(0, &[20, 40])),
        no_trade(NoTrade::NoThesis)
    );
}

#[test]
fn the_thesis_needs_the_configured_number_of_context_rungs_on_its_side() {
    let no_trade = |reason| FusedOutcome::NoTrade(reason);
    let up = |strength: f64| FusedOutcome::Trade {
        direction: Direction::Up,
        strength: Strength::new(strength).unwrap(),
    };
    // By default two of the rungs of 20, 40 and 80 minutes must agree.
    assert_eq!(
        outcome("", &evidence(10, &[20])),
        no_trade(NoTrade::NoContext)
    );
    // Two votes on the same rung are one rung.
    assert_eq!(
        outcome("", &evidence(10, &[20, 25])),
        no_trade(NoTrade::NoContext)
    );
    assert_eq!(outcome("", &evidence(10, &[20, 80])), up(0.4));
    // The strength is that of the weakest link, here the 40-minute rung.
    let uneven = sided("", 10, &[(20, 0.4), (40, 0.2), (80, 0.9)]);
    assert_eq!(outcome("", &uneven), up(0.2));
    // A rung that takes the other side is a conflict, however many agree.
    let split = sided("", 10, &[(20, 0.4), (40, 0.4), (80, -0.4)]);
    assert_eq!(
        outcome("", &split),
        no_trade(NoTrade::ThesisContextConflict)
    );
    // One rung is enough only when the settings say so.
    let one = "fusion.min_context_rungs = 1";
    assert_eq!(outcome(one, &sided(one, 10, &[(20, 0.4)])), up(0.4));
}
