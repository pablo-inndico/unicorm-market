use crate::{
    EvidenceMetric, EvidenceSnapshot, INTERNAL_MEASUREMENT_SCHEMA_VERSION, MeasurementError,
    MeasurementUnit, SettingsCandidate, bps_to_fraction, bps_to_percent, coverage_bps,
    fraction_to_bps, micros_to_millis_floor, micros_to_seconds, micros_to_seconds_floor,
    millis_to_micros, quote_notional, ratio_to_bps, ratio_to_percent, relative_change_bps,
    seconds_to_micros, spread_bps,
};

#[test]
fn quote_rate_rejects_a_zero_duration_instead_of_inventing_a_rate() {
    assert_eq!(
        crate::quote_amount_per_second(1.0, 0),
        Err(MeasurementError::ZeroWindow)
    );
}

#[test]
fn quote_rate_has_one_checked_canonical_definition() {
    use crate::quote_amount_per_second as rate;
    assert_eq!(rate(100.0, 500_000), Ok(200.0));
    assert_eq!(rate(100.0, 2_000_000), Ok(50.0));
    assert_eq!(rate(0.0, 1), Ok(0.0));
    assert_eq!(rate(1.0, 0), Err(MeasurementError::ZeroWindow));
    assert_eq!(rate(-1.0, 1), Err(MeasurementError::OutOfRange));
    for value in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        assert_eq!(rate(value, 1), Err(MeasurementError::NonFinite));
    }
    assert_eq!(rate(f64::MAX, 1), Err(MeasurementError::NonFinite));
    assert_eq!(rate(f64::from_bits(1), u64::MAX), Ok(0.0));
    assert_eq!(rate(-0.0, 1).unwrap().to_bits(), (-0.0_f64).to_bits());
}

#[test]
fn measurement_contract_has_a_stable_version_and_unit_codes() {
    assert_eq!(INTERNAL_MEASUREMENT_SCHEMA_VERSION, 1);
    let units = [
        MeasurementUnit::UnixMicroseconds,
        MeasurementUnit::Microseconds,
        MeasurementUnit::BasisPoints,
        MeasurementUnit::Fraction,
        MeasurementUnit::Ratio,
        MeasurementUnit::QuotePerBase,
        MeasurementUnit::BaseQuantity,
        MeasurementUnit::QuoteAmount,
        MeasurementUnit::Events,
        MeasurementUnit::EventsPerSecond,
        MeasurementUnit::QuotePerSecond,
        MeasurementUnit::Count,
        MeasurementUnit::Snapshots,
    ];
    for unit in units {
        assert_eq!(MeasurementUnit::from_code(unit.code()), Ok(unit));
        assert!(!unit.label().is_empty());
    }
    assert_eq!(
        MeasurementUnit::from_code("unknown"),
        Err(MeasurementError::UnknownUnit)
    );
}

#[test]
fn boundary_time_conversions_are_checked_and_canonical() {
    assert_eq!(seconds_to_micros(12), Ok(12_000_000));
    assert_eq!(millis_to_micros(250), Ok(250_000));
    assert_eq!(micros_to_millis_floor(250_999), 250);
    assert_eq!(micros_to_seconds(1_500_000), 1.5);
    assert_eq!(micros_to_seconds_floor(1_500_000), 1);
    assert_eq!(seconds_to_micros(u64::MAX), Err(MeasurementError::Overflow));
}

#[test]
fn settings_validate_canonical_temporal_domains_directly() {
    let mut candidate = SettingsCandidate::minimal("BTCUSDT");
    candidate.operation_horizon_us = 999_999;
    assert!(candidate.validate().is_err());

    let mut candidate = SettingsCandidate::minimal("BTCUSDT");
    candidate.open_interest_poll_us = 999_999;
    assert!(candidate.validate().is_err());
}

#[test]
fn applied_settings_and_derived_policy_are_already_canonical() {
    let candidate = SettingsCandidate::minimal("BTCUSDT");
    assert_eq!(candidate.operation_horizon_us, 600_000_000);
    assert_eq!(candidate.stale_after_us, 3_000_000);
    assert_eq!(candidate.recovery_backoff_us, 250_000);
    assert_eq!(candidate.open_interest_poll_us, 5_000_000);

    let port = crate::SettingsPort::new();
    let snapshot = port.apply(candidate).expect("canonical settings");
    let applied = snapshot.candidate();
    assert_eq!(applied.futures_freshness_us, 3_000_000);
    assert_eq!(applied.spot_freshness_us, 3_000_000);
    assert_eq!(applied.open_interest_freshness_us, 15_000_000);
    assert_eq!(applied.liquidation_freshness_us, 5_000_000);
    assert_eq!(applied.max_cross_source_skew_us, 1_000_000);
    assert_eq!(
        snapshot.operation_profile().policy.operation_horizon_us,
        applied.operation_horizon_us
    );
}

#[test]
fn relative_units_reject_non_finite_or_out_of_domain_values() {
    assert_eq!(fraction_to_bps(0.25), Ok(2_500.0));
    assert_eq!(bps_to_fraction(2_500.0), Ok(0.25));
    assert_eq!(ratio_to_bps(-0.0001), Ok(-1.0));
    assert_eq!(ratio_to_percent(-0.25), Ok(-25.0));
    assert_eq!(bps_to_percent(2_500.0), Ok(25.0));
    assert_eq!(fraction_to_bps(-0.1), Err(MeasurementError::OutOfRange));
    assert_eq!(fraction_to_bps(1.1), Err(MeasurementError::OutOfRange));
    assert_eq!(bps_to_fraction(f64::NAN), Err(MeasurementError::NonFinite));
    let change = relative_change_bps(101.0, 100.0).expect("valid relative change");
    assert!((change - 100.0).abs() < 1e-9);
    assert_eq!(
        relative_change_bps(101.0, 0.0),
        Err(MeasurementError::NonPositive)
    );
    let spread = spread_bps(100.0, 101.0).expect("valid spread");
    assert!((spread - 99.502_487_562_189_06).abs() < 1e-9);
}

#[test]
fn finite_ratio_to_bps_overflow_is_rejected() {
    for value in [f64::MAX, -f64::MAX] {
        assert_eq!(ratio_to_bps(value), Err(MeasurementError::NonFinite));
    }
}

#[test]
fn finite_ratio_to_percent_overflow_is_rejected() {
    for value in [f64::MAX, -f64::MAX] {
        assert_eq!(ratio_to_percent(value), Err(MeasurementError::NonFinite));
    }
}

#[test]
fn finite_relative_division_overflow_is_rejected() {
    assert_eq!(
        relative_change_bps(f64::MAX, f64::MIN_POSITIVE),
        Err(MeasurementError::NonFinite)
    );
}

#[test]
fn finite_relative_scaling_overflow_is_rejected() {
    assert_eq!(
        relative_change_bps(f64::MAX, 1.0),
        Err(MeasurementError::NonFinite)
    );
}

#[test]
fn finite_measurement_results_keep_frozen_bits_and_underflow_behavior() {
    for (current, reference, bits) in [
        (101.0, 100.0, 0x4059_0000_0000_0006),
        (99.0, 100.0, 0xc059_0000_0000_0006),
        (1.0, 3.0, 0xc0ba_0aaa_aaaa_aaab),
        (1e-300, 1e300, 0xc0c3_8800_0000_0000),
    ] {
        assert_eq!(
            relative_change_bps(current, reference).unwrap().to_bits(),
            bits
        );
    }
    for zero in [0.0_f64, -0.0_f64] {
        assert_eq!(ratio_to_bps(zero).unwrap().to_bits(), zero.to_bits());
        assert_eq!(ratio_to_percent(zero).unwrap().to_bits(), zero.to_bits());
    }
    assert!(ratio_to_bps(1e300).unwrap().is_finite());
    assert!(ratio_to_percent(-1e300).unwrap().is_finite());
}

#[test]
fn quote_notional_and_coverage_have_one_definition() {
    assert_eq!(quote_notional(100.0, 2.5), Ok(250.0));
    assert_eq!(
        quote_notional(-1.0, 2.5),
        Err(MeasurementError::NonPositive)
    );
    assert_eq!(coverage_bps(5_000, 10_000), Ok(5_000));
    assert_eq!(coverage_bps(20_000, 10_000), Ok(10_000));
    assert_eq!(coverage_bps(1, 0), Err(MeasurementError::ZeroWindow));
}

#[test]
fn evidence_wire_round_trips_typed_units_and_rejects_unknown_codes() {
    let mut snapshot = EvidenceSnapshot::unavailable();
    snapshot.executed_flow.metrics.push(EvidenceMetric {
        name: "signed_quote_notional".to_owned(),
        value: Some(25.0),
        unit: MeasurementUnit::QuoteAmount,
    });
    let wire = crate::evidence_wire::encode_evidence(&snapshot);
    let decoded = crate::evidence_wire::decode_evidence(&wire).expect("typed evidence wire");
    assert_eq!(
        decoded.measurement_schema_version,
        INTERNAL_MEASUREMENT_SCHEMA_VERSION
    );
    assert_eq!(
        decoded.executed_flow.metrics[0].unit,
        MeasurementUnit::QuoteAmount
    );

    let unknown = wire.replacen(":quote", ":unknown", 1);
    assert_eq!(
        crate::evidence_wire::decode_evidence(&unknown),
        Err("invalid measurement unit".to_owned())
    );

    let legacy = wire.rsplit_once('^').expect("version suffix").0;
    let decoded_legacy =
        crate::evidence_wire::decode_evidence(legacy).expect("legacy evidence wire");
    assert_eq!(decoded_legacy.measurement_schema_version, 0);
}
