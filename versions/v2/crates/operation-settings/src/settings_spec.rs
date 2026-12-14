#![cfg(test)]
use crate::{OperationCandidate, OperationSettingsError};
use std::sync::Arc;

#[test]
fn defaults_are_valid_and_state_the_documented_parameters() {
    let candidate = OperationCandidate::default();
    assert_eq!(candidate.validate(), Ok(()));
    assert_eq!(candidate.ofi.z_threshold, 2.5);
    assert_eq!(candidate.barriers.target_multiple, 1.5);
    assert_eq!(candidate.calibration.min_samples, 50);
    assert_eq!(candidate.warmup.live_secs, 600);
    assert!(candidate.control.required);
    assert_eq!(candidate.control.min_advantage_bps, 0.0);
}

#[test]
fn text_overrides_only_the_named_keys() {
    let text = "# operator file\nofi.z_threshold = 3.0\n\ncontrol.min_advantage_bps = 1.5\n";
    let candidate = OperationCandidate::parse(text).unwrap();
    assert_eq!(candidate.ofi.z_threshold, 3.0);
    assert_eq!(candidate.control.min_advantage_bps, 1.5);
    assert_eq!(candidate.sweep, OperationCandidate::default().sweep);
}

#[test]
fn unknown_duplicate_and_malformed_entries_are_rejected() {
    let unknown = OperationCandidate::parse("ofi.zscore = 3");
    assert_eq!(
        unknown,
        Err(OperationSettingsError::UnknownKey("ofi.zscore".to_owned()))
    );
    let duplicate = OperationCandidate::parse("ofi.z_threshold = 3\nofi.z_threshold = 4");
    assert_eq!(
        duplicate,
        Err(OperationSettingsError::DuplicateKey(
            "ofi.z_threshold".to_owned()
        ))
    );
    let value = OperationCandidate::parse("ofi.z_threshold = high");
    assert_eq!(
        value,
        Err(OperationSettingsError::InvalidValue(
            "ofi.z_threshold".to_owned()
        ))
    );
    assert_eq!(
        OperationCandidate::parse("just words"),
        Err(OperationSettingsError::Malformed(1))
    );
}

#[test]
fn rendered_text_round_trips_and_fingerprints_the_values() {
    let mut candidate = OperationCandidate::default();
    candidate.depletion.exhausted = 0.9;
    let again = OperationCandidate::parse(&candidate.render()).unwrap();
    assert_eq!(again, candidate);
    assert_eq!(again.fingerprint(), candidate.fingerprint());
    assert_ne!(
        candidate.fingerprint(),
        OperationCandidate::default().fingerprint()
    );
}

#[test]
fn invalid_values_never_become_a_snapshot() {
    let rejected = |edit: fn(&mut OperationCandidate), key: &str| {
        let mut candidate = OperationCandidate::default();
        edit(&mut candidate);
        let expected = Err(OperationSettingsError::OutOfRange(key.to_owned()));
        assert_eq!(candidate.validate(), expected, "{key}");
        assert!(candidate.accept(1).is_err(), "{key}");
    };
    rejected(|c| c.ofi.z_threshold = f64::NAN, "ofi.z_threshold");
    rejected(|c| c.ofi.fast_window_ms = 6_000, "ofi.fast_window_ms");
    rejected(|c| c.sweep.min_share = 0.4, "sweep.min_share");
    rejected(|c| c.depletion.intact = 0.9, "depletion.intact");
    rejected(
        |c| c.context.extreme_fraction = 0.6,
        "context.extreme_fraction",
    );
    rejected(|c| c.barriers.stop_min_bps = 90.0, "barriers.stop_min_bps");
    rejected(
        |c| c.cadence.path_max_gap_secs = 600,
        "cadence.path_max_gap_secs",
    );
    rejected(|c| c.calibration.min_samples = 5, "calibration.min_samples");
    rejected(|c| c.context.min_coverage = 0.3, "context.min_coverage");
    rejected(|c| c.cadence.feed_stall_secs = 1, "cadence.feed_stall_secs");
    rejected(|c| c.calibration.capacity = 40, "calibration.capacity");
}

#[test]
fn the_warm_up_and_the_control_rule_cannot_be_configured_away() {
    // Warm-up shorter than the volatility window would trade on a partial
    // estimate; a negative advantage would admit signals worse than no signal.
    let mut short = OperationCandidate::default();
    short.warmup.live_secs = 60;
    assert_eq!(
        short.validate(),
        Err(OperationSettingsError::OutOfRange(
            "warmup.live_secs".to_owned()
        ))
    );
    let mut negative = OperationCandidate::default();
    negative.control.min_advantage_bps = -1.0;
    assert_eq!(
        negative.validate(),
        Err(OperationSettingsError::OutOfRange(
            "control.min_advantage_bps".to_owned()
        ))
    );
}

#[test]
fn an_accepted_snapshot_is_immutable_shared_and_identified() {
    let candidate = OperationCandidate::default();
    let snapshot = candidate.accept(7).unwrap();
    let shared = Arc::clone(&snapshot);
    assert_eq!(shared.revision(), 7);
    assert_eq!(shared.fingerprint(), candidate.fingerprint());
    assert_eq!(shared.ofi.z_threshold, 2.5);
    assert_eq!(shared.candidate(), &candidate);
    assert!(Arc::ptr_eq(&snapshot, &shared));
}
