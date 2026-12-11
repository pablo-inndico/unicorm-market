#![cfg(test)]
//! The fusion always states how the slow votes are split, also when it
//! names no side: agreement shares of the instant, never a probability.
use super::spec::{NOW_US, agreed, settings, vote};
use crate::{
    Agreement, DecisionInstant, Evidence, EvidenceFamily, FusedOutcome, HorizonRole, NoTrade, fuse,
};

fn fused(evidence: &[Evidence]) -> (FusedOutcome, Agreement) {
    let settings = settings();
    let instant = DecisionInstant::new(NOW_US, settings.fingerprint());
    let fused = fuse(evidence, instant, &settings);
    (fused.outcome(), fused.reading())
}

fn near(left: f64, right: f64) {
    assert!((left - right).abs() < 1e-12, "{left} is not {right}");
}

/// A thesis and a context that each hold a family on either side.
fn split(sign: f64) -> Vec<Evidence> {
    vec![
        vote(EvidenceFamily::OrderFlow, HorizonRole::Thesis, 0.9 * sign),
        vote(EvidenceFamily::Structure, HorizonRole::Thesis, -0.3 * sign),
        vote(EvidenceFamily::OrderFlow, HorizonRole::Context, 0.5 * sign),
        vote(EvidenceFamily::Liquidity, HorizonRole::Timing, 0.8 * sign),
    ]
}

#[test]
fn every_role_states_its_net_also_when_there_is_no_trade() {
    // Timing points the other way: no trade, and the numbers are there.
    let mut evidence = agreed(1.0);
    evidence[3] = vote(EvidenceFamily::Liquidity, HorizonRole::Timing, -0.8);
    let (outcome, reading) = fused(&evidence);
    assert_eq!(outcome, FusedOutcome::NoTrade(NoTrade::TimingNotAligned));
    near(reading.thesis_net().unwrap(), 0.6);
    near(reading.context_nets()[0].unwrap(), 0.4);
    assert_eq!(reading.context_nets()[1], None);
    assert_eq!(reading.context_nets()[2], None);
    near(reading.risk_net().unwrap(), 0.5);
    near(reading.timing_net().unwrap(), -0.8);
}

#[test]
fn the_shares_are_the_slow_voting_strength_of_each_side_family_by_family() {
    let (_, reading) = fused(&split(1.0));
    // up = 0.9 + 0.5, down = 0.3; risk and timing are not counted.
    near(reading.long_share(), 1.4 / 1.7);
    near(reading.short_share(), 0.3 / 1.7);
    near(reading.conflict(), 1.0 - (1.4 - 0.3) / 1.7);
    near(reading.thesis_net().unwrap(), 0.3);
}

#[test]
fn mirrored_evidence_swaps_the_shares_and_keeps_the_conflict() {
    let (_, up) = fused(&split(1.0));
    let (_, down) = fused(&split(-1.0));
    near(up.long_share(), down.short_share());
    near(up.short_share(), down.long_share());
    near(up.conflict(), down.conflict());
    near(up.thesis_net().unwrap(), -down.thesis_net().unwrap());
}

#[test]
fn unanimous_votes_have_no_conflict_and_no_votes_have_no_share() {
    let (_, agreed_up) = fused(&agreed(1.0));
    near(agreed_up.long_share(), 1.0);
    near(agreed_up.short_share(), 0.0);
    near(agreed_up.conflict(), 0.0);
    let (outcome, empty) = fused(&[]);
    assert_eq!(outcome, FusedOutcome::NoTrade(NoTrade::NoThesis));
    assert_eq!(empty, Agreement::default());
    near(empty.long_share() + empty.short_share(), 0.0);
}

#[test]
fn the_reading_is_the_same_for_the_same_evidence_in_any_order() {
    let mut reversed = split(1.0);
    reversed.reverse();
    assert_eq!(fused(&reversed), fused(&split(1.0)));
    for reading in [fused(&split(1.0)).1, fused(&split(-1.0)).1] {
        for share in [
            reading.long_share(),
            reading.short_share(),
            reading.conflict(),
        ] {
            assert!((0.0..=1.0).contains(&share));
        }
    }
}
