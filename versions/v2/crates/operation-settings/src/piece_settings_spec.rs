#![cfg(test)]
//! Every directional piece reads its threshold, its saturation and its
//! validity window from the operation settings, within fixed bounds.
use crate::{OperationCandidate, OperationSettingsError};

fn rejected(text: &str) -> Option<OperationSettingsError> {
    OperationCandidate::parse(text).unwrap().validate().err()
}

fn out_of_range(key: &str) -> Option<OperationSettingsError> {
    Some(OperationSettingsError::OutOfRange(key.to_owned()))
}

#[test]
fn piece_defaults_are_valid_and_expose_one_vote_scale() {
    let candidate = OperationCandidate::default();
    assert_eq!(candidate.validate(), Ok(()));
    let scale = candidate.pieces.ofi.scale();
    assert_eq!(scale.threshold(), 2.5);
    assert_eq!(scale.saturation(), 5.0);
    assert_eq!(scale.valid_for_us(), 5_000_000);
}

#[test]
fn piece_keys_are_read_rendered_and_fingerprinted() {
    let candidate = OperationCandidate::parse("piece_ofi.saturation = 6.0").unwrap();
    assert_eq!(candidate.pieces.ofi.saturation, 6.0);
    assert!(candidate.render().contains("piece_ofi.saturation = 6.0"));
    assert_eq!(
        OperationCandidate::parse(&candidate.render()),
        Ok(candidate)
    );
    assert_ne!(
        candidate.fingerprint(),
        OperationCandidate::default().fingerprint()
    );
}

#[test]
fn an_unknown_piece_or_key_is_rejected() {
    for text in ["piece_nothing.threshold = 1", "piece_ofi.weight = 1"] {
        assert!(matches!(
            OperationCandidate::parse(text),
            Err(OperationSettingsError::UnknownKey(_))
        ));
    }
}

#[test]
fn a_vote_scale_has_floors_and_ceilings_no_file_can_move() {
    for (text, key) in [
        ("piece_ofi.threshold = 0", "piece_ofi.threshold"),
        ("piece_ofi.threshold = -1", "piece_ofi.threshold"),
        ("piece_ofi.threshold = NaN", "piece_ofi.threshold"),
        ("piece_ofi.saturation = 2.4", "piece_ofi.saturation"),
        ("piece_ofi.saturation = inf", "piece_ofi.saturation"),
        ("piece_ofi.saturation = 100.1", "piece_ofi.saturation"),
        ("piece_ofi.valid_for_us = 99999", "piece_ofi.valid_for_us"),
        (
            "piece_ofi.valid_for_us = 86400000001",
            "piece_ofi.valid_for_us",
        ),
    ] {
        assert_eq!(rejected(text), out_of_range(key), "{text}");
    }
}

/// Every piece section of the candidate, by its text prefix.
const MEASURED_PIECES: [&str; 14] = [
    "piece_ofi",
    "piece_queue_depletion",
    "piece_best_imbalance",
    "piece_sweep",
    "piece_trend",
    "piece_vwap_deviation",
    "piece_trade_imbalance",
    "piece_trade_count_imbalance",
    "piece_multi_level_ofi",
    "piece_depth_imbalance",
    "piece_spot_perp_basis",
    "piece_liquidation_imbalance",
    "piece_top_position_change",
    "piece_top_account_change",
];

#[test]
fn every_measured_piece_has_a_bounded_section_of_its_own() {
    for prefix in MEASURED_PIECES {
        for key in ["threshold", "saturation", "valid_for_us"] {
            let key = [prefix, ".", key].concat();
            let text = [key.as_str(), " = 0"].concat();
            assert_eq!(rejected(&text), out_of_range(&key), "{text}");
        }
    }
}
