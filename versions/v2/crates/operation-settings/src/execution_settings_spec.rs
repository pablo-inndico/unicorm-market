#![cfg(test)]
use crate::{ExecutionChoice, OperationCandidate, OperationSettingsError};

fn rejected(text: &str) -> Option<OperationSettingsError> {
    OperationCandidate::parse(text).unwrap().validate().err()
}

#[test]
fn execution_is_off_by_default_and_carries_the_values_the_simulation_had_as_literals() {
    let candidate = OperationCandidate::default();
    assert_eq!(candidate.validate(), Ok(()));
    let e = candidate.execution;
    assert_eq!(e.mode, ExecutionChoice::Off);
    assert_eq!((e.stale_after_us, e.max_spread_bps), (3_000_000, 10.0));
    assert_eq!(
        (e.minimum_expected_utility_bps, e.uncertainty_lambda),
        (0.5, 1.0)
    );
    assert_eq!(
        (e.liquidation_distance_bps, e.liquidation_floor_multiple),
        (1_000.0, 5.0)
    );
    assert_eq!(e.max_concurrent_positions, 1);
    assert_eq!(
        (e.capital_quote, e.exposure_fraction, e.leverage),
        (1_200.0, 0.25, 10.0)
    );
    assert_eq!((e.max_notional_quote, e.loss_fraction), (5_000.0, 0.006_25));
    assert_eq!((e.maker_fee_bps, e.taker_fee_bps), (2.0, 5.0));
    assert_eq!(
        (e.quantity_step, e.min_quantity, e.min_notional_quote),
        (0.001, 0.001, 100.0)
    );
}

#[test]
fn every_mode_is_read_and_changes_the_fingerprint() {
    let off = OperationCandidate::default();
    for (text, mode) in [
        ("shadow", ExecutionChoice::Shadow),
        ("real", ExecutionChoice::Real),
    ] {
        let candidate = OperationCandidate::parse(&format!("execution.mode = {text}")).unwrap();
        assert_eq!(candidate.execution.mode, mode);
        assert_eq!(candidate.validate(), Ok(()));
        assert_ne!(candidate.fingerprint(), off.fingerprint());
        assert!(
            candidate
                .render()
                .contains(&format!("execution.mode = {text}"))
        );
    }
    assert_eq!(
        OperationCandidate::parse("execution.mode = live").err(),
        Some(OperationSettingsError::InvalidValue(
            "execution.mode".to_owned()
        ))
    );
}

#[test]
fn execution_keys_outside_their_bounds_are_refused() {
    for (key, value) in [
        ("stale_after_us", "499999"),
        ("stale_after_us", "60000001"),
        ("max_spread_bps", "0"),
        ("max_spread_bps", "100.1"),
        ("minimum_expected_utility_bps", "-0.1"),
        ("uncertainty_lambda", "-1"),
        ("uncertainty_lambda", "10.1"),
        ("liquidation_distance_bps", "0"),
        ("liquidation_floor_multiple", "0.9"),
        ("max_concurrent_positions", "0"),
        ("max_concurrent_positions", "2"),
        ("capital_quote", "0"),
        ("exposure_fraction", "1.01"),
        ("leverage", "0.5"),
        ("leverage", "126"),
        ("max_notional_quote", "0"),
        ("loss_fraction", "0"),
        ("loss_fraction", "0.051"),
        ("maker_fee_bps", "-1"),
        ("taker_fee_bps", "101"),
        ("quantity_step", "0"),
        ("min_quantity", "0"),
        ("min_notional_quote", "-1"),
        ("capital_quote", "NaN"),
    ] {
        let key = format!("execution.{key}");
        let expected = Some(OperationSettingsError::OutOfRange(key.clone()));
        assert_eq!(
            rejected(&format!("{key} = {value}")),
            expected,
            "{key} = {value}"
        );
    }
}

#[test]
fn the_times_of_the_execution_are_stated_in_microseconds_and_bounded() {
    let e = OperationCandidate::default().execution;
    assert_eq!(e.protection_confirmation_us, 2_000_000);
    assert_eq!(e.heartbeat_us, 30_000_000);
    assert_eq!(e.status_period_us, 5_000_000);
    for (key, value) in [
        ("protection_confirmation_us", "99999"),
        ("protection_confirmation_us", "60000001"),
        ("heartbeat_us", "999999"),
        ("heartbeat_us", "600000001"),
        ("status_period_us", "999999"),
        ("status_period_us", "600000001"),
    ] {
        let key = format!("execution.{key}");
        let expected = Some(OperationSettingsError::OutOfRange(key.clone()));
        assert_eq!(
            rejected(&format!("{key} = {value}")),
            expected,
            "{key} = {value}"
        );
    }
}

/// The example file of the change folder, exactly as it is kept there.
const MEASUREMENT_RUN: &str = include_str!(
    "../../../../../openspec/changes/unify-entry-flow/measurement-run.operation.settings"
);

#[test]
fn the_proposed_measurement_run_file_loads_validates_and_has_its_fingerprint() {
    use crate::{DirectionMode, ExecutionChoice};
    let accepted = OperationCandidate::parse(MEASUREMENT_RUN)
        .unwrap()
        .accept(1)
        .unwrap();
    assert_eq!(accepted.direction.host.mode, DirectionMode::Measure);
    assert_eq!(accepted.execution.mode, ExecutionChoice::Shadow);
    let intake = &accepted.intake;
    assert_eq!(intake.depth_silence_us, 5_000_000);
    assert_eq!(intake.trades_silence(), Some(30_000_000));
    assert_eq!(intake.mark_price_silence(), Some(10_000_000));
    // Everything else is the default: only the two modes differ from it.
    let mut expected = OperationCandidate::default();
    expected.direction.host.mode = DirectionMode::Measure;
    expected.execution.mode = ExecutionChoice::Shadow;
    assert_eq!(accepted.candidate(), &expected);
    // Any edit of the file changes this number and must be deliberate.
    assert_eq!(accepted.fingerprint(), 13_930_266_784_396_151_554);
}
