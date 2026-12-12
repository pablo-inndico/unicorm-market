#![cfg(test)]
//! Every piece is read the same way: one frozen instant in, one evidence out.
use crate::{
    Abstention, DecisionInstant, Direction, Evidence, EvidenceDescriptor, EvidenceFamily,
    EvidencePiece, HorizonRole, PieceContractError, Strength, evaluate,
};

const NOW_US: u64 = 1_700_000_000_000_000;
const FINGERPRINT: u64 = 7;

fn instant() -> DecisionInstant {
    DecisionInstant::new(NOW_US, FINGERPRINT)
}

fn named(piece: &'static str) -> EvidenceDescriptor {
    EvidenceDescriptor::new(
        piece,
        EvidenceFamily::OrderFlow,
        HorizonRole::Timing,
        1_000_000,
    )
    .unwrap()
}

/// A piece whose state was already updated; reading it changes nothing.
struct Fixed {
    answers_as: &'static str,
    observed_at_us: u64,
    fingerprint: u64,
}

impl Fixed {
    fn honest() -> Self {
        Self {
            answers_as: "fixed",
            observed_at_us: NOW_US,
            fingerprint: FINGERPRINT,
        }
    }
}

impl EvidencePiece for Fixed {
    fn descriptor(&self) -> EvidenceDescriptor {
        named("fixed")
    }

    fn evidence_at(&self, _instant: DecisionInstant) -> Evidence {
        let strength = Strength::new(0.4).unwrap();
        Evidence::vote(
            named(self.answers_as),
            Direction::Down,
            strength,
            self.observed_at_us,
            self.fingerprint,
        )
        .unwrap()
    }
}

#[test]
fn a_piece_read_twice_at_the_same_instant_gives_equal_evidence() {
    let piece = Fixed::honest();
    let first = evaluate(&piece, instant()).unwrap();
    let second = evaluate(&piece, instant()).unwrap();
    assert_eq!(first, second);
    assert_eq!(first.vote_at(NOW_US), Some(Direction::Down));
}

#[test]
fn evidence_under_another_piece_name_is_rejected() {
    let piece = Fixed {
        answers_as: "someone-else",
        ..Fixed::honest()
    };
    assert_eq!(
        evaluate(&piece, instant()),
        Err(PieceContractError::ForeignDescriptor)
    );
}

#[test]
fn evidence_observed_after_the_decision_instant_is_rejected() {
    let piece = Fixed {
        observed_at_us: NOW_US + 1,
        ..Fixed::honest()
    };
    assert_eq!(
        evaluate(&piece, instant()),
        Err(PieceContractError::ObservedAfterInstant)
    );
}

#[test]
fn evidence_computed_under_other_settings_is_rejected() {
    let piece = Fixed {
        fingerprint: FINGERPRINT + 1,
        ..Fixed::honest()
    };
    assert_eq!(
        evaluate(&piece, instant()),
        Err(PieceContractError::ForeignSettings)
    );
}

#[test]
fn an_abstaining_piece_is_a_valid_answer() {
    struct Cold;
    impl EvidencePiece for Cold {
        fn descriptor(&self) -> EvidenceDescriptor {
            named("cold")
        }
        fn evidence_at(&self, instant: DecisionInstant) -> Evidence {
            Evidence::abstain(
                self.descriptor(),
                Abstention::WarmingUp,
                instant.exchange_time_us(),
                instant.settings_fingerprint(),
            )
        }
    }
    let evidence = evaluate(&Cold, instant()).unwrap();
    assert_eq!(evidence.abstention(), Some(Abstention::WarmingUp));
}
