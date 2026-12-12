//! The invariants every directional piece must keep, checked the same way
//! for all of them.
use std::sync::Arc;

use v2_operation_settings::{OperationCandidate, OperationSnapshot};

use super::{DirectionPiece, Frozen, Measured};
use crate::{
    Abstention, DecisionInstant, Direction, Evidence, EvidenceError, PieceContractError, evaluate,
};

/// Exchange time every reading of these checks is observed at.
pub(crate) const AT_US: u64 = 1_700_000_000_000_000;

/// How a piece is built from one frozen reading.
pub(crate) type Build<I> =
    fn(Frozen<I>, &OperationSnapshot) -> Result<DirectionPiece, EvidenceError>;

pub(crate) fn settings() -> Arc<OperationSnapshot> {
    OperationCandidate::default().accept(1).unwrap()
}

fn built<I>(build: Build<I>, measured: Measured<I>) -> DirectionPiece {
    build(Frozen::new(measured, AT_US), &settings()).unwrap()
}

fn read_at(piece: &DirectionPiece, now_us: u64) -> Evidence {
    evaluate(
        piece,
        DecisionInstant::new(now_us, piece.settings_fingerprint()),
    )
    .unwrap()
}

/// Signed strength of the piece on `input`, zero when it abstains.
pub(crate) fn strength<I>(build: Build<I>, input: I) -> f64 {
    read_at(&built(build, Measured::Ready(input)), AT_US).signed_strength_at(AT_US)
}

/// Why the piece abstains on `input`, if it does.
pub(crate) fn reason<I>(build: Build<I>, input: I) -> Option<Abstention> {
    read_at(&built(build, Measured::Ready(input)), AT_US).abstention()
}

/// `up` must vote up and `down`, its mirror image, must vote down.
pub(crate) fn holds<I: Clone>(build: Build<I>, up: I, down: I) {
    let piece = built(build, Measured::Ready(up.clone()));
    let rising = read_at(&piece, AT_US);
    let falling = read_at(&built(build, Measured::Ready(down)), AT_US);

    // Sign symmetry: a mirrored input gives the mirrored vote.
    assert_eq!(rising.vote_at(AT_US), Some(Direction::Up));
    assert_eq!(falling.vote_at(AT_US), Some(Direction::Down));
    near(
        rising.signed_strength_at(AT_US),
        -falling.signed_strength_at(AT_US),
    );
    // Bounded strength.
    let fraction = rising.strength_at(AT_US).fraction();
    assert!(fraction > 0.0 && fraction <= 1.0, "{fraction}");
    // Determinism: the same input and settings give the same evidence.
    assert_eq!(read_at(&built(build, Measured::Ready(up)), AT_US), rising);
    assert_eq!(
        crate::EvidencePiece::descriptor(&piece),
        rising.descriptor()
    );
    // Expiry: the vote lives exactly its validity window.
    let last_us = rising.expires_at_us();
    assert!(last_us > AT_US);
    assert_eq!(rising.vote_at(last_us), Some(Direction::Up));
    assert_eq!(rising.vote_at(last_us + 1), None);
    // A reading past its window abstains as stale instead of voting late.
    assert_eq!(
        read_at(&piece, last_us).vote_at(last_us),
        Some(Direction::Up)
    );
    let stale = read_at(&piece, last_us + 1);
    assert_eq!(stale.abstention(), Some(Abstention::StaleInput));
    // Insufficient or untrusted data abstains with its reason.
    let warming = read_at(&built(build, Measured::WarmingUp), AT_US);
    assert_eq!(warming.abstention(), Some(Abstention::WarmingUp));
    let invalid = read_at(&built(build, Measured::Invalid), AT_US);
    assert_eq!(invalid.abstention(), Some(Abstention::InputInvalid));
    // The evidence carries the settings it was produced under.
    let fingerprint = settings().fingerprint();
    assert_eq!(rising.settings_fingerprint(), fingerprint);
    assert_eq!(
        evaluate(&piece, DecisionInstant::new(AT_US, fingerprint ^ 1)),
        Err(PieceContractError::ForeignSettings)
    );
}

/// Asserts two strengths are equal up to float rounding.
pub(crate) fn near(actual: f64, expected: f64) {
    assert!((actual - expected).abs() < 1e-9, "{actual} != {expected}");
}
