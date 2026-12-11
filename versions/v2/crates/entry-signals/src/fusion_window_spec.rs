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

/// An up vote of `family` for `role` that observed `window_us`.
fn vote(family: EvidenceFamily, role: HorizonRole, signed: f64, window_us: u64) -> Evidence {
    let descriptor = EvidenceDescriptor::new("probe", family, role, 10_000_000)
        .unwrap()
        .observing(window_us);
    let direction = if signed > 0.0 {
        Direction::Up
    } else {
        Direction::Down
    };
    let strength = Strength::new(signed.abs()).unwrap();
    Evidence::vote(
        descriptor,
        direction,
        strength,
        NOW_US,
        settings("").fingerprint(),
    )
    .unwrap()
}

fn outcome(text: &str, evidence: &[Evidence]) -> FusedOutcome {
    let settings = settings(text);
    // The fingerprint of the votes is that of the default settings, so the
    // rule under test is read from `text` only through keys the votes ignore.
    let votes: Vec<Evidence> = evidence.to_vec();
    fuse(
        &votes,
        DecisionInstant::new(NOW_US, settings.fingerprint()),
        &settings,
    )
    .outcome()
}

/// Thesis over `thesis` minutes, context over each of `context` minutes,
/// and short risk and timing votes, all up.
fn evidence(thesis: u64, context: &[u64]) -> Vec<Evidence> {
    use EvidenceFamily::{Liquidity, OrderFlow, Structure};
    let mut all = vec![
        vote(OrderFlow, HorizonRole::Thesis, 0.6, thesis * MINUTE_US),
        vote(OrderFlow, HorizonRole::Risk, 0.5, 30_000_000),
        vote(Liquidity, HorizonRole::Timing, 0.8, 1_000_000),
    ];
    for minutes in context {
        all.push(vote(
            Structure,
            HorizonRole::Context,
            0.4,
            minutes * MINUTE_US,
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
