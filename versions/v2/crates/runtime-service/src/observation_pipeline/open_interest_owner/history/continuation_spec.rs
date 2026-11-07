use super::{super::HistoricalClassification, *};
use v2_market_observation::*;
use v2_runtime_core::{SettingsCandidate, SettingsPort};

fn settings() -> SharedSettingsSnapshot {
    SettingsPort::new()
        .apply(SettingsCandidate::minimal("BTCUSDT"))
        .unwrap()
}
fn observation(s: &SharedSettingsSnapshot, end: u64, value: f64) -> TypedObservation {
    let source = SourceIdentity::new(
        VenueId::Binance,
        MarketFamily::UsdM,
        PairIdentity::new(s.pair().as_str()).unwrap(),
        SourceRoute::HistoricalOpenInterest,
        IdentityProvenance::PayloadVerified,
        1,
        s.revision(),
        s.fingerprint(),
    );
    Observation::new(
        ObservationHeader::new(
            DataClass::ProviderAggregateSample,
            ObservationFamily::HistoricalOpenInterest,
            ProviderSampleIdentity::new(source, end, end, end.saturating_add(1)).unwrap(),
            [],
        ),
        ObservationPayload::HistoricalOpenInterest {
            open_interest_compatibility_base: value,
            provider_reported_value: value,
            provider_value_unit: ProviderReportedValueUnit::Unspecified,
            period: HistoricalOpenInterestPeriod::FiveMinutes,
            request_started_us: end,
            request_sequence: 1,
            late_by_us: 0,
        },
    )
}
fn classify(
    l: &mut HistoricalTupleLedger,
    s: &SharedSettingsSnapshot,
    capture: Option<&BaseCaptureRunId>,
    end: u64,
    value: f64,
) -> HistoricalClassification {
    l.classify(
        observation(s, end, value),
        s.revision(),
        s.fingerprint(),
        capture,
    )
}
fn commit(
    l: &mut HistoricalTupleLedger,
    s: &SharedSettingsSnapshot,
    capture: &BaseCaptureRunId,
    end: u64,
    value: f64,
) {
    let HistoricalClassification::Candidate(row) = classify(l, s, Some(capture), end, value) else {
        panic!("new tuple candidate");
    };
    l.commit(row);
}

#[test]
fn restored_older_retained_duplicate_and_changed_keys_precede_temporal_regression() {
    let s = settings();
    let a = BaseCaptureRunId::new("capture-a").unwrap();
    let mut l = HistoricalTupleLedger::default();
    for end in 1..=35 {
        commit(&mut l, &s, &a, end, end as f64);
    }
    let state = HistoricalLedgerState::try_from((&l, &s, 100)).unwrap();
    assert_eq!(state.retained_len, 30);
    assert_eq!(state.retained[0].unwrap().period_end_us, 6);
    let mut b = HistoricalTupleLedger::try_from((state, &s, 100)).unwrap();
    assert_eq!(
        classify(&mut b, &s, Some(&a), 6, 6.0),
        HistoricalClassification::ExactDuplicate,
        "retained older key must be found before the greatest-time regression gate"
    );
    assert_eq!(
        classify(&mut b, &s, Some(&a), 6, 7.0),
        HistoricalClassification::ChangedTuple
    );
    assert_eq!(
        classify(&mut b, &s, Some(&a), 5, 5.0),
        HistoricalClassification::TemporalRegression
    );
}

fn snapshot(
    l: &HistoricalTupleLedger,
    s: &SharedSettingsSnapshot,
    cut: u64,
) -> HistoricalLedgerState {
    HistoricalLedgerState::try_from((l, s, cut)).unwrap()
}
fn restored(
    l: &HistoricalTupleLedger,
    s: &SharedSettingsSnapshot,
    cut: u64,
) -> HistoricalTupleLedger {
    HistoricalTupleLedger::try_from((snapshot(l, s, cut), s, cut)).unwrap()
}

#[test]
fn fixed_thirty_row_order_and_next_pop_preserve_exact_admitted_state() {
    let s = settings();
    let a = BaseCaptureRunId::new("capture-a").unwrap();
    let mut l = HistoricalTupleLedger::default();
    for end in 1..=35 {
        commit(&mut l, &s, &a, end, end as f64);
    }
    let mut b = restored(&l, &s, 100);
    assert_eq!(snapshot(&l, &s, 100), snapshot(&b, &s, 100));
    // Classification alone does not commit a row or advance the greatest time.
    assert!(matches!(
        classify(&mut l, &s, Some(&a), 36, 36.0),
        HistoricalClassification::Candidate(_)
    ));
    assert_eq!(snapshot(&l, &s, 100), snapshot(&b, &s, 100));
    commit(&mut l, &s, &a, 36, 36.0);
    commit(&mut b, &s, &a, 36, 36.0);
    assert_eq!(snapshot(&l, &s, 100), snapshot(&b, &s, 100));
    assert_eq!(snapshot(&b, &s, 100).retained[0].unwrap().period_end_us, 7);
    assert_eq!(
        classify(&mut b, &s, Some(&a), 6, 6.0),
        HistoricalClassification::TemporalRegression
    );
}

#[test]
fn capture_bound_empty_after_settings_rejection_and_stale_binding_are_not_rebound_on_restore() {
    let s = settings();
    let a = BaseCaptureRunId::new("capture-a").unwrap();
    let newer = BaseCaptureRunId::new("capture-b").unwrap();
    let mut l = HistoricalTupleLedger::default();
    let mut wrong = observation(&s, 1, 1.0);
    wrong.header.sample.source.settings_revision += 1;
    assert_eq!(
        l.classify(wrong, s.revision(), s.fingerprint(), Some(&a)),
        HistoricalClassification::SettingsMismatch
    );
    let mut b = restored(&l, &s, 100);
    assert_eq!(snapshot(&b, &s, 100).capture, Some(a.clone()));
    assert_eq!(snapshot(&b, &s, 100).retained_len, 0);
    commit(&mut l, &s, &a, 1, 1.0);
    commit(&mut b, &s, &a, 1, 1.0);
    b = restored(&b, &s, 100);
    assert_eq!(snapshot(&b, &s, 100).capture, Some(a));
    assert_eq!(
        l.classify(wrong, s.revision(), s.fingerprint(), Some(&newer)),
        b.classify(wrong, s.revision(), s.fingerprint(), Some(&newer))
    );
    let after = snapshot(&b, &s, 100);
    assert_eq!(after.capture, Some(newer));
    assert_eq!(after.retained_len, 0);
    assert_eq!(after.greatest_period_end_us, 0);
    assert_eq!(snapshot(&l, &s, 100), after);
}

#[test]
fn independent_numeric_bits_signed_zero_and_max_end_are_preserved() {
    let s = settings();
    let a = BaseCaptureRunId::new("capture-a").unwrap();
    let mut l = HistoricalTupleLedger::default();
    commit(&mut l, &s, &a, u64::MAX - 1, -0.0);
    commit(&mut l, &s, &a, u64::MAX, f64::MAX);
    let mut b = restored(&l, &s, u64::MAX);
    assert_eq!(snapshot(&l, &s, u64::MAX), snapshot(&b, &s, u64::MAX));
    let first = snapshot(&b, &s, u64::MAX).retained[0].unwrap();
    assert_eq!(first.open_interest_bits, (-0.0f64).to_bits());
    assert_eq!(first.provider_value_bits, (-0.0f64).to_bits());
    let mut changed = observation(&s, u64::MAX - 1, -0.0);
    if let ObservationPayload::HistoricalOpenInterest {
        provider_reported_value,
        ..
    } = &mut changed.payload
    {
        *provider_reported_value = 0.0;
    }
    assert_eq!(
        b.classify(changed, s.revision(), s.fingerprint(), Some(&a)),
        HistoricalClassification::ChangedTuple
    );
    assert_eq!(
        classify(&mut b, &s, Some(&a), u64::MAX, f64::MAX),
        HistoricalClassification::ExactDuplicate
    );
}

#[test]
fn empty_unbound_state_does_not_commit_and_first_zero_period_end_remains_legal() {
    let s = settings();
    let a = BaseCaptureRunId::new("capture-a").unwrap();
    let mut l = HistoricalTupleLedger::default();
    let mut b = restored(&l, &s, 100);
    for ledger in [&mut l, &mut b] {
        let HistoricalClassification::Candidate(row) = classify(ledger, &s, None, 0, 0.0) else {
            panic!("unbound candidate");
        };
        ledger.commit(row);
        assert_eq!(snapshot(ledger, &s, 100).retained_len, 0);
        commit(ledger, &s, &a, 0, 0.0);
    }
    assert_eq!(snapshot(&l, &s, 100), snapshot(&b, &s, 100));
    assert_eq!(snapshot(&restored(&b, &s, 100), &s, 100).retained_len, 1);
}

#[test]
fn malformed_schema_scope_count_packing_order_bits_capture_and_greatest_are_rejected() {
    let s = settings();
    let a = BaseCaptureRunId::new("capture-a").unwrap();
    let mut l = HistoricalTupleLedger::default();
    for end in 1..=30 {
        commit(&mut l, &s, &a, end, end as f64);
    }
    let good = snapshot(&l, &s, 100);
    type Mutate = fn(&mut HistoricalLedgerState);
    for mutate in [
        |x: &mut HistoricalLedgerState| x.schema_version += 1,
        |x| x.retained_len = 31,
        |x| x.retained[0] = None,
        |x| x.retained_len = 29,
        |x| x.capture = None,
        |x| x.greatest_period_end_us += 1,
        |x| x.retained[1].as_mut().unwrap().period_end_us = 1,
        |x| x.retained[0].as_mut().unwrap().pair = PairIdentity::new("ETHUSDT").unwrap(),
        |x| x.retained[0].as_mut().unwrap().open_interest_bits = f64::NAN.to_bits(),
        |x| x.retained[0].as_mut().unwrap().provider_value_bits = f64::INFINITY.to_bits(),
        |x| x.retained[0].as_mut().unwrap().provider_value_bits = (-1.0f64).to_bits(),
    ] as [Mutate; 11]
    {
        let mut bad = good.clone();
        mutate(&mut bad);
        assert!(HistoricalTupleLedger::try_from((bad, &s, 100)).is_err());
    }
    assert!(HistoricalTupleLedger::try_from((good.clone(), &s, 29)).is_err());
    let mut changed = s.candidate().clone();
    changed.observation_policy.reference_queue_capacity += 1;
    let changed = SettingsPort::new().apply(changed).unwrap();
    assert!(HistoricalTupleLedger::try_from((good, &changed, 100)).is_err());
    let mut empty = snapshot(&HistoricalTupleLedger::default(), &s, 100);
    empty.greatest_period_end_us = 1;
    assert!(HistoricalTupleLedger::try_from((empty, &s, 100)).is_err());
}

#[test]
fn fixed_header_retains_same_complete_settings_and_bounded_capture_identifier() {
    assert!(std::mem::size_of::<HistoricalLedgerState>() < 4096);
    let s = settings();
    let a = BaseCaptureRunId::new("a".repeat(128)).unwrap();
    let mut l = HistoricalTupleLedger::default();
    commit(&mut l, &s, &a, 1, 1.0);
    let state = snapshot(&l, &s, 100);
    assert!(std::sync::Arc::ptr_eq(&state.settings, &s));
    assert_eq!(state.capture.as_ref().unwrap().as_str().len(), 128);
    assert_eq!(snapshot(&restored(&l, &s, 100), &s, 100), state);
}
