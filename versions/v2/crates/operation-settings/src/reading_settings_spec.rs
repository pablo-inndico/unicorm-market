#![cfg(test)]
//! The live reading settings: the share the winning side must hold and
//! the thresholds of the state of the move.
use crate::{OperationCandidate, OperationSettingsError};

fn rejected(text: &str) -> Option<OperationSettingsError> {
    OperationCandidate::parse(text).unwrap().validate().err()
}

fn out_of_range(key: &str) -> Option<OperationSettingsError> {
    Some(OperationSettingsError::OutOfRange(key.to_owned()))
}

#[test]
fn the_winning_side_share_is_a_bounded_fingerprinted_key() {
    let text = OperationCandidate::default().render();
    assert!(text.contains("fusion.min_side_share = 0.6"), "{text}");
    for text in [
        "fusion.min_side_share = 0.49",
        "fusion.min_side_share = 1.01",
    ] {
        assert_eq!(rejected(text), out_of_range("fusion.min_side_share"));
    }
    let moved = OperationCandidate::parse("fusion.min_side_share = 0.7").unwrap();
    assert_eq!(moved.validate(), Ok(()));
    assert_ne!(
        moved.fingerprint(),
        OperationCandidate::default().fingerprint()
    );
}

#[test]
fn the_state_of_the_move_reads_bounded_keys_and_never_vetoes_by_default() {
    let text = OperationCandidate::default().render();
    for line in [
        "move_state.continue_min = 0.2",
        "move_state.deteriorate_min = 0.2",
        "move_state.revert_min = 0.4",
        "move_state.veto = false",
    ] {
        assert!(text.contains(line), "{line}");
    }
    for key in ["continue_min", "deteriorate_min", "revert_min"] {
        let key = format!("move_state.{key}");
        assert_eq!(rejected(&format!("{key} = 1.01")), out_of_range(&key));
    }
    // A reversal is never easier to reach than a deterioration.
    assert_eq!(
        rejected("move_state.revert_min = 0.1"),
        out_of_range("move_state.revert_min")
    );
    let vetoing = OperationCandidate::parse("move_state.veto = true").unwrap();
    assert_eq!(vetoing.validate(), Ok(()));
    assert_ne!(
        vetoing.fingerprint(),
        OperationCandidate::default().fingerprint()
    );
}
