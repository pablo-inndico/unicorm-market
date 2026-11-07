use v2_market_dataset::BaseCaptureRunId;
use v2_market_observation::{
    DataClass, HistoricalOpenInterestPeriod, IdentityProvenance, MarketFamily, Observation,
    ObservationFamily, ObservationHeader, ObservationPayload, PairIdentity,
    ProviderReportedValueUnit, ProviderSampleIdentity, SourceIdentity, SourceRoute, VenueId,
};

use super::history::{HistoricalClassification, HistoricalTupleLedger};

fn observation(
    period_end_us: u64,
    value: f64,
    revision: u64,
) -> v2_market_observation::TypedObservation {
    let source = SourceIdentity::new(
        VenueId::Binance,
        MarketFamily::UsdM,
        PairIdentity::new("BTCUSDT").unwrap(),
        SourceRoute::HistoricalOpenInterest,
        IdentityProvenance::PayloadVerified,
        1,
        revision,
        11,
    );
    let sample =
        ProviderSampleIdentity::new(source, period_end_us, period_end_us, period_end_us + 1)
            .unwrap();
    Observation::new(
        ObservationHeader::new(
            DataClass::ProviderAggregateSample,
            ObservationFamily::HistoricalOpenInterest,
            sample,
            [],
        ),
        ObservationPayload::HistoricalOpenInterest {
            open_interest_compatibility_base: value,
            provider_reported_value: value * 10.0,
            provider_value_unit: ProviderReportedValueUnit::Unspecified,
            period: HistoricalOpenInterestPeriod::FiveMinutes,
            request_started_us: period_end_us,
            request_sequence: 1,
            late_by_us: 1,
        },
    )
}

#[test]
fn ledger_classifies_in_precedence_order_and_commits_only_when_told() {
    let capture = BaseCaptureRunId::new("capture-a").unwrap();
    let mut ledger = HistoricalTupleLedger::default();
    let row = observation(100, 2.0, 7);
    let HistoricalClassification::Candidate(tuple) = ledger.classify(row, 7, 11, Some(&capture))
    else {
        panic!("new row must be a candidate")
    };
    assert!(matches!(
        ledger.classify(row, 7, 11, Some(&capture)),
        HistoricalClassification::Candidate(_)
    ));
    ledger.commit(tuple);
    assert_eq!(
        ledger.classify(row, 7, 11, Some(&capture)),
        HistoricalClassification::ExactDuplicate
    );
    assert_eq!(
        ledger.classify(observation(100, 3.0, 7), 7, 11, Some(&capture)),
        HistoricalClassification::ChangedTuple
    );
    assert_eq!(
        ledger.classify(observation(90, 1.0, 7), 7, 11, Some(&capture)),
        HistoricalClassification::TemporalRegression
    );
    assert_eq!(
        ledger.classify(observation(100, 2.0, 8), 7, 11, Some(&capture)),
        HistoricalClassification::SettingsMismatch
    );
}

#[test]
fn capture_rotation_resets_the_fixed_ledger() {
    let capture_a = BaseCaptureRunId::new("capture-a").unwrap();
    let capture_b = BaseCaptureRunId::new("capture-b").unwrap();
    let row = observation(100, 2.0, 7);
    let mut ledger = HistoricalTupleLedger::default();
    let HistoricalClassification::Candidate(tuple) = ledger.classify(row, 7, 11, Some(&capture_a))
    else {
        panic!("candidate")
    };
    ledger.commit(tuple);

    assert!(matches!(
        ledger.classify(row, 7, 11, Some(&capture_b)),
        HistoricalClassification::Candidate(_)
    ));
}
