#![cfg(test)]
//! The fusion never weighs a piece by hand: families agree first, roles
//! agree next, thesis and context choose the side and timing only triggers.
use std::sync::Arc;

use v2_operation_settings::{OperationCandidate, OperationSnapshot};

use crate::{
    Abstention, DecisionInstant, Direction, Evidence, EvidenceDescriptor, EvidenceFamily,
    FusedOutcome, HorizonRole, NoTrade, Strength, fuse,
};

pub(super) const NOW_US: u64 = 1_700_000_000_000_000;
const VALID_US: u64 = 10_000_000;

pub(super) fn settings() -> Arc<OperationSnapshot> {
    // These rules are stated over one context rung; `fusion_window_spec`
    // covers the number of rungs.
    let one_rung = OperationCandidate::parse("fusion.min_context_rungs = 1");
    one_rung.unwrap().accept(1).unwrap()
}

fn descriptor(name: &'static str, family: EvidenceFamily, role: HorizonRole) -> EvidenceDescriptor {
    // Each slow role observes exactly its shortest admissible window.
    let window_us = match role {
        HorizonRole::Thesis => settings().direction.ladder.thesis_us,
        HorizonRole::Context => settings().direction.ladder.context_us()[0],
        HorizonRole::Risk | HorizonRole::Timing => 0,
    };
    EvidenceDescriptor::new(name, family, role, VALID_US)
        .unwrap()
        .observing(window_us)
}

pub(super) fn vote_at(
    family: EvidenceFamily,
    role: HorizonRole,
    signed: f64,
    observed_us: u64,
) -> Evidence {
    let direction = if signed > 0.0 {
        Direction::Up
    } else {
        Direction::Down
    };
    let strength = Strength::new(signed.abs()).unwrap();
    let fingerprint = settings().fingerprint();
    Evidence::vote(
        descriptor("probe", family, role),
        direction,
        strength,
        observed_us,
        fingerprint,
    )
    .unwrap()
}

pub(super) fn vote(family: EvidenceFamily, role: HorizonRole, signed: f64) -> Evidence {
    vote_at(family, role, signed, NOW_US)
}

/// Thesis, context, risk and timing agree on `sign`, from three families.
pub(super) fn agreed(sign: f64) -> Vec<Evidence> {
    vec![
        vote(EvidenceFamily::OrderFlow, HorizonRole::Thesis, 0.6 * sign),
        vote(EvidenceFamily::Structure, HorizonRole::Context, 0.4 * sign),
        vote(EvidenceFamily::OrderFlow, HorizonRole::Risk, 0.5 * sign),
        vote(EvidenceFamily::Liquidity, HorizonRole::Timing, 0.8 * sign),
    ]
}

fn outcome(evidence: &[Evidence]) -> FusedOutcome {
    let settings = settings();
    fuse(
        evidence,
        DecisionInstant::new(NOW_US, settings.fingerprint()),
        &settings,
    )
    .outcome()
}

fn trade(direction: Direction, strength: f64) -> FusedOutcome {
    FusedOutcome::Trade {
        direction,
        strength: Strength::new(strength).unwrap(),
    }
}

#[test]
fn agreeing_roles_give_the_side_with_the_strength_of_the_weakest_role() {
    assert_eq!(outcome(&agreed(1.0)), trade(Direction::Up, 0.4));
}

#[test]
fn mirrored_evidence_gives_the_mirrored_decision() {
    assert_eq!(outcome(&agreed(-1.0)), trade(Direction::Down, 0.4));
}

#[test]
fn the_same_evidence_in_any_order_gives_the_same_decision() {
    let mut reversed = agreed(1.0);
    reversed.reverse();
    assert_eq!(outcome(&reversed), outcome(&agreed(1.0)));
    assert_eq!(outcome(&agreed(1.0)), outcome(&agreed(1.0)));
}

#[test]
fn the_decision_carries_its_instant_and_the_settings_fingerprint() {
    let settings = settings();
    let instant = DecisionInstant::new(NOW_US, settings.fingerprint());
    let fused = fuse(&agreed(1.0), instant, &settings);
    assert_eq!(fused.instant_us(), NOW_US);
    assert_eq!(fused.settings_fingerprint(), settings.fingerprint());
    let foreign = DecisionInstant::new(NOW_US, settings.fingerprint() ^ 1);
    let refused = fuse(&agreed(1.0), foreign, &settings);
    assert_eq!(
        refused.outcome(),
        FusedOutcome::NoTrade(NoTrade::ForeignSettings)
    );
}

#[test]
fn expired_future_or_foreign_evidence_never_counts() {
    let thesis = |observed_us| {
        vote_at(
            EvidenceFamily::OrderFlow,
            HorizonRole::Thesis,
            0.6,
            observed_us,
        )
    };
    for stale_thesis in [thesis(NOW_US - VALID_US - 1), thesis(NOW_US + 1)] {
        let mut evidence = agreed(1.0);
        evidence[0] = stale_thesis;
        assert_eq!(outcome(&evidence), FusedOutcome::NoTrade(NoTrade::NoThesis));
    }
    let mut evidence = agreed(1.0);
    let strength = Strength::new(0.6).unwrap();
    let other = descriptor("probe", EvidenceFamily::OrderFlow, HorizonRole::Thesis);
    evidence[0] = Evidence::vote(other, Direction::Up, strength, NOW_US, 7).unwrap();
    assert_eq!(outcome(&evidence), FusedOutcome::NoTrade(NoTrade::NoThesis));
}

#[test]
fn an_abstention_is_never_a_vote() {
    let mut evidence = agreed(1.0);
    let thesis = descriptor("probe", EvidenceFamily::OrderFlow, HorizonRole::Thesis);
    evidence[0] = Evidence::abstain(
        thesis,
        Abstention::NoSignal,
        NOW_US,
        settings().fingerprint(),
    );
    assert_eq!(outcome(&evidence), FusedOutcome::NoTrade(NoTrade::NoThesis));
    assert_eq!(outcome(&[]), FusedOutcome::NoTrade(NoTrade::NoThesis));
}

#[test]
fn a_single_family_cannot_produce_a_side_alone() {
    let roles = [
        HorizonRole::Thesis,
        HorizonRole::Context,
        HorizonRole::Risk,
        HorizonRole::Timing,
    ];
    let one_family: Vec<Evidence> = roles
        .iter()
        .map(|role| vote(EvidenceFamily::OrderFlow, *role, 0.9))
        .collect();
    assert_eq!(
        outcome(&one_family),
        FusedOutcome::NoTrade(NoTrade::TooFewFamilies)
    );
}

#[test]
fn thesis_and_context_must_both_exist_and_agree() {
    let mut conflict = agreed(1.0);
    conflict[1] = vote(EvidenceFamily::Structure, HorizonRole::Context, -0.4);
    assert_eq!(
        outcome(&conflict),
        FusedOutcome::NoTrade(NoTrade::ThesisContextConflict)
    );
    let mut no_context = agreed(1.0);
    no_context.remove(1);
    assert_eq!(
        outcome(&no_context),
        FusedOutcome::NoTrade(NoTrade::NoContext)
    );
}

#[test]
fn timing_only_triggers_and_never_chooses_the_side() {
    let mut waiting = agreed(1.0);
    waiting.remove(3);
    assert_eq!(
        outcome(&waiting),
        FusedOutcome::NoTrade(NoTrade::TimingNotAligned)
    );
    let mut against = agreed(1.0);
    against[3] = vote(EvidenceFamily::Liquidity, HorizonRole::Timing, -0.8);
    assert_eq!(
        outcome(&against),
        FusedOutcome::NoTrade(NoTrade::TimingNotAligned)
    );
    let timing_alone = [vote(EvidenceFamily::Liquidity, HorizonRole::Timing, 1.0)];
    assert_eq!(
        outcome(&timing_alone),
        FusedOutcome::NoTrade(NoTrade::NoThesis)
    );
}

#[test]
fn risk_evidence_against_the_side_vetoes_and_missing_risk_does_not() {
    let mut vetoed = agreed(1.0);
    vetoed[2] = vote(EvidenceFamily::Derivatives, HorizonRole::Risk, -0.5);
    assert_eq!(
        outcome(&vetoed),
        FusedOutcome::NoTrade(NoTrade::RiskOpposes)
    );
    let mut silent = agreed(1.0);
    silent.remove(2);
    assert_eq!(outcome(&silent), trade(Direction::Up, 0.4));
}

#[test]
fn a_family_split_inside_a_role_takes_no_side() {
    let mut split = agreed(1.0);
    split.push(vote(EvidenceFamily::OrderFlow, HorizonRole::Thesis, -0.6));
    assert_eq!(outcome(&split), FusedOutcome::NoTrade(NoTrade::NoThesis));
}
