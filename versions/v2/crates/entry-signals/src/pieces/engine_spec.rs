//! One rule turns any signed measurement into a vote, so no piece invents
//! its own and none carries a weight.
use v2_operation_settings::OperationCandidate;

use super::{DirectionPiece, Frozen, Measured, PieceIdentity};
use crate::{
    Abstention, DecisionInstant, Direction, EvidenceFamily, HorizonRole, PieceContractError,
    evaluate,
};

const NOW_US: u64 = 1_700_000_000_000_000;
const IDENTITY: PieceIdentity = PieceIdentity {
    name: "probe",
    family: EvidenceFamily::OrderFlow,
    role: HorizonRole::Timing,
};

fn piece(measured: Measured<f64>, observed_at_us: u64) -> DirectionPiece {
    let settings = OperationCandidate::default().accept(3).unwrap();
    // Default OFI scale: threshold 2.5, saturation 5.0, valid for 5 s.
    let scale = settings.pieces.ofi.scale();
    let frozen = Frozen::new(measured, observed_at_us);
    DirectionPiece::new(IDENTITY, scale, frozen, &settings).unwrap()
}

fn read(piece: &DirectionPiece, now_us: u64) -> crate::Evidence {
    evaluate(
        piece,
        DecisionInstant::new(now_us, piece.settings_fingerprint()),
    )
    .unwrap()
}

#[test]
fn the_sign_gives_the_side_and_the_magnitude_over_saturation_gives_the_strength() {
    let up = read(&piece(Measured::Ready(4.0), NOW_US), NOW_US);
    assert_eq!(up.vote_at(NOW_US), Some(Direction::Up));
    assert_eq!(up.strength_at(NOW_US).fraction(), 0.8);

    let down = read(&piece(Measured::Ready(-4.0), NOW_US), NOW_US);
    assert_eq!(down.vote_at(NOW_US), Some(Direction::Down));
    assert_eq!(down.signed_strength_at(NOW_US), -0.8);
}

#[test]
fn strength_is_full_at_saturation_and_never_above_it() {
    for value in [5.0, 50.0, f64::MAX] {
        let evidence = read(&piece(Measured::Ready(value), NOW_US), NOW_US);
        assert_eq!(evidence.strength_at(NOW_US).fraction(), 1.0);
    }
}

#[test]
fn a_measurement_at_the_threshold_votes_and_one_below_it_abstains() {
    let at = read(&piece(Measured::Ready(2.5), NOW_US), NOW_US);
    assert_eq!(at.vote_at(NOW_US), Some(Direction::Up));
    assert_eq!(at.strength_at(NOW_US).fraction(), 0.5);

    let below = read(&piece(Measured::Ready(-2.499), NOW_US), NOW_US);
    assert_eq!(below.abstention(), Some(Abstention::NoSignal));
}

#[test]
fn a_missing_invalid_or_non_finite_measurement_abstains_with_its_reason() {
    let warming = read(&piece(Measured::WarmingUp, NOW_US), NOW_US);
    assert_eq!(warming.abstention(), Some(Abstention::WarmingUp));
    let invalid = read(&piece(Measured::Invalid, NOW_US), NOW_US);
    assert_eq!(invalid.abstention(), Some(Abstention::InputInvalid));
    let nan = read(&piece(Measured::Ready(f64::NAN), NOW_US), NOW_US);
    assert_eq!(nan.abstention(), Some(Abstention::InputInvalid));
}

#[test]
fn a_measurement_older_than_its_validity_window_abstains_as_stale() {
    let piece = piece(Measured::Ready(4.0), NOW_US);
    let last_fresh = NOW_US + 5_000_000;
    assert_eq!(
        read(&piece, last_fresh).vote_at(last_fresh),
        Some(Direction::Up)
    );

    let late = last_fresh + 1;
    let stale = read(&piece, late);
    assert_eq!(stale.abstention(), Some(Abstention::StaleInput));
    assert_eq!(stale.observed_at_us(), late);
}

#[test]
fn a_vote_expires_with_its_validity_window() {
    let evidence = read(&piece(Measured::Ready(4.0), NOW_US), NOW_US);
    assert_eq!(evidence.expires_at_us(), NOW_US + 5_000_000);
    assert_eq!(evidence.vote_at(NOW_US + 5_000_001), None);
}

#[test]
fn a_measurement_from_after_the_decision_instant_is_invalid_input() {
    let evidence = read(&piece(Measured::Ready(4.0), NOW_US + 1), NOW_US);
    assert_eq!(evidence.abstention(), Some(Abstention::InputInvalid));
}

#[test]
fn the_piece_carries_the_fingerprint_of_the_settings_it_was_built_from() {
    let piece = piece(Measured::Ready(4.0), NOW_US);
    let expected = OperationCandidate::default().fingerprint();
    assert_eq!(piece.settings_fingerprint(), expected);
    assert_eq!(read(&piece, NOW_US).settings_fingerprint(), expected);
    assert_eq!(
        evaluate(&piece, DecisionInstant::new(NOW_US, expected + 1)),
        Err(PieceContractError::ForeignSettings)
    );
}

#[test]
fn a_piece_moved_to_a_rung_keeps_its_family_and_vote_under_the_rung_name_and_role() {
    let original = piece(Measured::Ready(4.0), NOW_US);
    let moved = original
        .on_rung("probe@thesis", HorizonRole::Thesis)
        .unwrap();
    let (before, after) = (read(&original, NOW_US), read(&moved, NOW_US));
    assert_eq!(after.piece(), "probe@thesis");
    assert_eq!(after.role(), HorizonRole::Thesis);
    assert_eq!(after.family(), before.family());
    assert_eq!(after.vote_at(NOW_US), before.vote_at(NOW_US));
    assert_eq!(after.strength_at(NOW_US), before.strength_at(NOW_US));
    assert_eq!(
        moved.settings_fingerprint(),
        original.settings_fingerprint()
    );
    assert!(original.on_rung(" ", HorizonRole::Context).is_err());
}

#[test]
fn a_piece_keeps_a_slow_role_only_when_its_measurement_is_defined_over_that_window() {
    const MINUTE_US: u64 = 60_000_000;
    let ladder = OperationCandidate::default().direction.ladder;
    // The role of `declared` once its measurement is defined over `nominal_us`.
    let role = |declared, nominal_us| {
        let moved = piece(Measured::Ready(4.0), NOW_US)
            .on_rung("probe", declared)
            .unwrap()
            .observing(nominal_us, u64::MAX, &ladder);
        read(&moved, NOW_US).role()
    };
    use HorizonRole::{Context, Risk, Thesis, Timing};
    // Thesis is ten minutes, the shortest context twenty, fast risk 30 s.
    assert_eq!(role(Thesis, 10 * MINUTE_US), Thesis);
    assert_eq!(role(Thesis, 3 * MINUTE_US), Risk);
    assert_eq!(role(Thesis, 29_999_999), Timing);
    assert_eq!(role(Context, 20 * MINUTE_US), Context);
    assert_eq!(role(Context, 19 * MINUTE_US), Risk);
    assert_eq!(role(Context, 0), Timing);
    // The short roles are never promoted, whatever they observe.
    assert_eq!(role(Risk, 80 * MINUTE_US), Risk);
    assert_eq!(role(Timing, 80 * MINUTE_US), Timing);

    // The evidence declares what existed, never more than the window.
    let window = |nominal_us, observed_us| {
        let young = piece(Measured::Ready(4.0), NOW_US).observing(nominal_us, observed_us, &ladder);
        read(&young, NOW_US).window_us()
    };
    assert_eq!(window(20 * MINUTE_US, 7 * MINUTE_US), 7 * MINUTE_US);
    assert_eq!(window(20 * MINUTE_US, 90 * MINUTE_US), 20 * MINUTE_US);
}

#[test]
fn a_piece_whose_move_is_not_spread_over_its_window_says_nothing() {
    let voting = piece(Measured::Ready(4.0), NOW_US);
    assert_eq!(read(&voting.confirmed(true), NOW_US), read(&voting, NOW_US));
    let quiet = read(&voting.confirmed(false), NOW_US);
    assert_eq!(quiet.abstention(), Some(Abstention::NoSignal));
    assert_eq!(quiet.vote_at(NOW_US), None);
    // What was not a measurement stays what it was.
    let warming = piece(Measured::WarmingUp, NOW_US).confirmed(false);
    assert_eq!(
        read(&warming, NOW_US).abstention(),
        Some(Abstention::WarmingUp)
    );
    let invalid = piece(Measured::Invalid, NOW_US).confirmed(false);
    assert_eq!(
        read(&invalid, NOW_US).abstention(),
        Some(Abstention::InputInvalid)
    );
    assert_eq!(voting.role(), HorizonRole::Timing);
}

#[test]
fn a_held_side_is_kept_below_the_threshold_until_the_reading_crosses_zero() {
    // Threshold 2.5, saturation 5: 1.0 alone says nothing.
    let below = piece(Measured::Ready(1.0), NOW_US);
    assert_eq!(
        read(&below, NOW_US).abstention(),
        Some(Abstention::NoSignal)
    );
    let held = below.holding(Some(Direction::Up));
    let kept = read(&held, NOW_US);
    assert_eq!(kept.vote_at(NOW_US), Some(Direction::Up));
    assert_eq!(kept.strength_at(NOW_US).fraction(), 0.2);
    // Unconfirmed, a held side is still kept.
    let unspread = held.confirmed(false);
    assert_eq!(read(&unspread, NOW_US).vote_at(NOW_US), Some(Direction::Up));
    // Zero, or the other side below the threshold, lets go.
    for value in [0.0, -1.0] {
        let crossed = piece(Measured::Ready(value), NOW_US).holding(Some(Direction::Up));
        assert_eq!(
            read(&crossed, NOW_US).abstention(),
            Some(Abstention::NoSignal)
        );
    }
    // A warm-up lets go too.
    let warming = piece(Measured::WarmingUp, NOW_US).holding(Some(Direction::Up));
    assert_eq!(
        read(&warming, NOW_US).abstention(),
        Some(Abstention::WarmingUp)
    );
}

#[test]
fn an_unconfirmed_reading_starts_no_vote_whatever_its_size() {
    let strong = piece(Measured::Ready(4.0), NOW_US).confirmed(false);
    assert_eq!(
        read(&strong, NOW_US).abstention(),
        Some(Abstention::NoSignal)
    );
    let flipped = strong.holding(Some(Direction::Down));
    assert_eq!(
        read(&flipped, NOW_US).abstention(),
        Some(Abstention::NoSignal)
    );
}
