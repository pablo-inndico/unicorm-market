#![cfg(test)]
use crate::{Horizons, OperationCandidate, OperationSettingsError};

#[test]
fn supervision_defaults_keep_every_dynamic_action_off() {
    let candidate = OperationCandidate::default();
    assert_eq!(candidate.validate(), Ok(()));
    assert_eq!(candidate.supervision.cadence_secs, 5);
    assert!(!candidate.ratchet.enabled);
    assert!(!candidate.extension.enabled);
    assert_eq!(
        candidate.response.horizons_secs,
        Horizons([1, 5, 15, 30, 60, 120, 300, 600])
    );
}

#[test]
fn horizons_parse_render_and_round_trip() {
    let text = "response.horizons_secs = 2,4,8,16,32,64,128,256";
    let candidate = OperationCandidate::parse(text).unwrap();
    assert_eq!(
        candidate.response.horizons_secs.0,
        [2, 4, 8, 16, 32, 64, 128, 256]
    );
    let again = OperationCandidate::parse(&candidate.render()).unwrap();
    assert_eq!(again, candidate);
    let short = OperationCandidate::parse("response.horizons_secs = 1,2,3");
    let key = "response.horizons_secs".to_owned();
    assert_eq!(short, Err(OperationSettingsError::InvalidValue(key)));
}

#[test]
fn unsafe_supervision_values_never_become_a_snapshot() {
    let rejected = |edit: fn(&mut OperationCandidate), key: &str| {
        let mut candidate = OperationCandidate::default();
        edit(&mut candidate);
        let expected = Err(OperationSettingsError::OutOfRange(key.to_owned()));
        assert_eq!(candidate.accept(1).map(|_| ()), expected);
    };
    rejected(
        |c| c.supervision.cadence_secs = 0,
        "supervision.cadence_secs",
    );
    rejected(
        |c| c.supervision.persistence_evals = 0,
        "supervision.persistence_evals",
    );
    rejected(
        |c| c.supervision.materiality_exit_bps = 0.1,
        "supervision.materiality_exit_bps",
    );
    rejected(
        |c| c.supervision.risk_aversion = -1.0,
        "supervision.risk_aversion",
    );
    rejected(
        |c| c.supervision.reduce_fraction = 1.0,
        "supervision.reduce_fraction",
    );
    rejected(|c| c.passage.time_bins = 0, "passage.time_bins");
    rejected(
        |c| c.passage.min_cell_samples = 3,
        "passage.min_cell_samples",
    );
    rejected(
        |c| c.ratchet.trigger_fraction = 1.5,
        "ratchet.trigger_fraction",
    );
    rejected(
        |c| c.extension.partial_fraction = 0.0,
        "extension.partial_fraction",
    );
    rejected(
        |c| c.extension.max_total_holding_secs = 60,
        "extension.max_total_holding_secs",
    );
    rejected(
        |c| c.response.horizons_secs = Horizons([5, 1, 15, 30, 60, 120, 300, 600]),
        "response.horizons_secs",
    );
    rejected(
        |c| c.response.horizons_secs = Horizons([1, 5, 15, 30, 60, 120, 300, 900]),
        "response.horizons_secs",
    );
    rejected(
        |c| c.volatility.short_minutes = 0,
        "volatility.short_minutes",
    );
    rejected(
        |c| c.volatility.medium_minutes = 5,
        "volatility.medium_minutes",
    );
}
