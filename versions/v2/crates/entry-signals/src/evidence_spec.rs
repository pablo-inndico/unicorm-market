#![cfg(test)]
//! Construction invariants of one piece of directional evidence.
use crate::{
    Abstention, Direction, Evidence, EvidenceDescriptor, EvidenceError, EvidenceFamily, Freshness,
    HorizonRole, Strength,
};

const OBSERVED_US: u64 = 1_700_000_000_000_000;
const VALID_FOR_US: u64 = 5_000_000;
const FINGERPRINT: u64 = 0xfeed;

fn descriptor() -> EvidenceDescriptor {
    EvidenceDescriptor::new(
        "ofi",
        EvidenceFamily::OrderFlow,
        HorizonRole::Timing,
        VALID_FOR_US,
    )
    .expect("valid descriptor")
}

fn up(strength: f64) -> Result<Evidence, EvidenceError> {
    let strength = Strength::new(strength)?;
    Evidence::vote(
        descriptor(),
        Direction::Up,
        strength,
        OBSERVED_US,
        FINGERPRINT,
    )
}

#[test]
fn strength_is_a_finite_fraction_between_zero_and_one() {
    assert_eq!(Strength::new(0.0).map(Strength::fraction), Ok(0.0));
    assert_eq!(Strength::new(1.0).map(Strength::fraction), Ok(1.0));
    for value in [
        -0.000_1,
        1.000_1,
        f64::NAN,
        f64::INFINITY,
        f64::NEG_INFINITY,
    ] {
        assert_eq!(Strength::new(value), Err(EvidenceError::StrengthOutOfRange));
    }
}

#[test]
fn a_descriptor_needs_a_name_and_a_validity_window() {
    let family = EvidenceFamily::Liquidity;
    assert_eq!(
        EvidenceDescriptor::new(" ", family, HorizonRole::Thesis, 1),
        Err(EvidenceError::UnnamedPiece)
    );
    assert_eq!(
        EvidenceDescriptor::new("walls", family, HorizonRole::Thesis, 0),
        Err(EvidenceError::NoValidityWindow)
    );
}

#[test]
fn a_fresh_vote_states_side_strength_role_family_and_identity() {
    let evidence = up(0.6).unwrap();
    assert_eq!(evidence.piece(), "ofi");
    assert_eq!(evidence.family(), EvidenceFamily::OrderFlow);
    assert_eq!(evidence.role(), HorizonRole::Timing);
    assert_eq!(evidence.observed_at_us(), OBSERVED_US);
    assert_eq!(evidence.expires_at_us(), OBSERVED_US + VALID_FOR_US);
    assert_eq!(evidence.settings_fingerprint(), FINGERPRINT);
    assert_eq!(evidence.freshness_at(OBSERVED_US), Freshness::Fresh);
    assert_eq!(evidence.vote_at(OBSERVED_US), Some(Direction::Up));
    assert_eq!(evidence.strength_at(OBSERVED_US).fraction(), 0.6);
    assert_eq!(evidence.signed_strength_at(OBSERVED_US), 0.6);
    assert_eq!(evidence.abstention(), None);
}

#[test]
fn a_down_vote_has_a_negative_signed_strength() {
    let strength = Strength::new(0.25).unwrap();
    let evidence = Evidence::vote(
        descriptor(),
        Direction::Down,
        strength,
        OBSERVED_US,
        FINGERPRINT,
    )
    .unwrap();
    assert_eq!(evidence.signed_strength_at(OBSERVED_US), -0.25);
}

#[test]
fn a_vote_without_strength_is_rejected_because_it_is_an_abstention() {
    assert_eq!(up(0.0), Err(EvidenceError::VoteWithoutStrength));
}

#[test]
fn an_abstention_carries_its_reason_no_vote_and_no_strength() {
    let evidence = Evidence::abstain(
        descriptor(),
        Abstention::WarmingUp,
        OBSERVED_US,
        FINGERPRINT,
    );
    assert_eq!(evidence.abstention(), Some(Abstention::WarmingUp));
    assert_eq!(evidence.vote_at(OBSERVED_US), None);
    assert_eq!(evidence.strength_at(OBSERVED_US).fraction(), 0.0);
    assert_eq!(evidence.signed_strength_at(OBSERVED_US), 0.0);
}

#[test]
fn stale_evidence_carries_no_vote() {
    let evidence = up(0.9).unwrap();
    let last_fresh = OBSERVED_US + VALID_FOR_US;
    assert_eq!(evidence.vote_at(last_fresh), Some(Direction::Up));

    let stale = last_fresh + 1;
    assert_eq!(evidence.freshness_at(stale), Freshness::Stale);
    assert_eq!(evidence.vote_at(stale), None);
    assert_eq!(evidence.strength_at(stale).fraction(), 0.0);
    assert_eq!(evidence.signed_strength_at(stale), 0.0);
}

#[test]
fn evidence_read_before_it_was_observed_carries_no_vote() {
    let evidence = up(0.9).unwrap();
    let before = OBSERVED_US - 1;
    assert_eq!(evidence.freshness_at(before), Freshness::NotYetObserved);
    assert_eq!(evidence.vote_at(before), None);
}

#[test]
fn a_validity_window_past_the_end_of_time_is_rejected() {
    let strength = Strength::new(0.5).unwrap();
    assert_eq!(
        Evidence::vote(descriptor(), Direction::Up, strength, u64::MAX, FINGERPRINT),
        Err(EvidenceError::ValidityOverflow)
    );
}

#[test]
fn evidence_is_a_plain_copyable_value() {
    let evidence = up(0.6).unwrap();
    let copy = evidence;
    assert_eq!(copy, evidence);
}
