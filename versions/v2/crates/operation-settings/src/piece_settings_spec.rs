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
const MEASURED_PIECES: [&str; 12] = [
    "piece_ofi",
    "piece_queue_depletion",
    "piece_best_imbalance",
    "piece_sweep",
    "piece_trend",
    "piece_trade_imbalance",
    "piece_multi_level_ofi",
    "piece_depth_imbalance",
    "piece_spot_perp_basis",
    "piece_liquidation_imbalance",
    "piece_liquidation_pressure",
    "piece_spot_lead",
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

/// The pieces ported from V1, by their text prefix.
const PORTED_PIECES: [&str; 7] = [
    "piece_absorption",
    "piece_flow_persistence",
    "piece_liquidity_persistence",
    "piece_depth_delta_pressure",
    "piece_shock",
    "piece_oi_delta_regime",
    "piece_forced_flow",
];

#[test]
fn every_ported_piece_has_a_bounded_section_of_its_own() {
    for prefix in PORTED_PIECES {
        for key in ["threshold", "saturation", "valid_for_us"] {
            let key = [prefix, ".", key].concat();
            let text = [key.as_str(), " = 0"].concat();
            assert_eq!(rejected(&text), out_of_range(&key), "{text}");
        }
    }
}

#[test]
fn the_constants_of_a_ported_formula_are_bounded_keys_with_the_v1_defaults() {
    let pieces = OperationCandidate::default().pieces;
    assert_eq!(pieces.absorption.imbalance_weight, 0.50);
    assert_eq!(pieces.flow_persistence.window, 8);
    assert_eq!(pieces.shock.spread_scale_bps, 6.0);
    assert_eq!(pieces.oi_delta_regime.min_oi_change, 0.0025);
    for (text, key) in [
        (
            "piece_absorption.imbalance_weight = 1.5",
            "piece_absorption.imbalance_weight",
        ),
        (
            "piece_absorption.resilience_floor = 1",
            "piece_absorption.resilience_floor",
        ),
        (
            "piece_flow_persistence.window = 1",
            "piece_flow_persistence.window",
        ),
        (
            "piece_flow_persistence.flow_weight = NaN",
            "piece_flow_persistence.flow_weight",
        ),
        (
            "piece_shock.spread_scale_bps = 0",
            "piece_shock.spread_scale_bps",
        ),
        (
            "piece_oi_delta_regime.oi_scale = 0",
            "piece_oi_delta_regime.oi_scale",
        ),
    ] {
        assert_eq!(rejected(text), out_of_range(key), "{text}");
    }
}

#[test]
fn new_pieces_read_bounded_keys_too() {
    let pieces = OperationCandidate::default().pieces;
    assert_eq!(pieces.cvd.minutes, 3);
    for (text, key) in [
        ("piece_cvd.minutes = 6", "piece_cvd.minutes"),
        ("piece_cvd.threshold = 0", "piece_cvd.threshold"),
    ] {
        assert_eq!(rejected(text), out_of_range(key), "{text}");
    }
}
