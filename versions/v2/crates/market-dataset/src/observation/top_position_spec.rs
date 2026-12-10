use super::*;
use crate::observation::{decode_segment, encode_segment};
use v2_market_observation::{positioning::top_position::TopTraderPositionRatioDetails, *};
use v2_runtime_core::MeasurementUnit;

fn raw() -> TypedObservation {
    let source = SourceIdentity::new(
        VenueId::Binance,
        MarketFamily::UsdM,
        PairIdentity::new("BTCUSDT").unwrap(),
        SourceRoute::TopTraderPositionRatio,
        IdentityProvenance::PayloadVerified,
        3,
        7,
        0,
    );
    Observation::new(
        ObservationHeader::new(
            DataClass::ProviderAggregateSample,
            ObservationFamily::TopTraderPositionRatio,
            ProviderSampleIdentity::new(source, 0, 1_000_000, 3_000_000).unwrap(),
            [],
        ),
        ObservationPayload::TopTraderPositionRatioDetails(TopTraderPositionRatioDetails {
            long_short_ratio: 2.5,
            long_position_fraction: 0.2,
            short_position_fraction: 0.4,
            period_us: 300_000_000,
            period_end_us: 1_000_000,
            request_started_us: 2_000_000,
            request_sequence: 7,
        }),
    )
}
fn row(value: Option<f64>) -> ObservationRecord {
    let metric = MetricSnapshot {
        identity: MetricIdentity::new(
            MetricId::TopTraderPositionRatioChange,
            FormulaId::RatioChangeV1,
            MeasurementUnit::Ratio,
            300_000_000,
        )
        .unwrap(),
        value,
        observed_at_us: 3_000_001,
        availability: if value.is_some() {
            ObservationAvailability::Authoritative
        } else {
            ObservationAvailability::Warming
        },
        limitations: LimitationSet::default(),
    };
    ObservationRecord::with_top_position(
        raw(),
        metric,
        TopTraderPositionRecordContext {
            application_ordinal: (1_u64 << 53) + 7,
            admitted_at_us: 3_000_001,
        },
    )
}

#[test]
fn p1_round_trip_preserves_exact_u64_context_and_distinct_metric_identity() {
    let row = row(Some(3.0));
    let bytes = encode_segment(std::slice::from_ref(&row)).unwrap();
    let mut suffix = b"P1".to_vec();
    suffix.extend_from_slice(&((1_u64 << 53) + 7).to_le_bytes());
    suffix.extend_from_slice(&3_000_001_u64.to_le_bytes());
    assert!(bytes.ends_with(&suffix));
    assert_eq!(decode_segment(&bytes).unwrap(), [row]);
    assert!(bytes.len() < 16 * 1024);
}

#[test]
fn raw_only_stays_readable_and_metrics_require_a_coherent_context() {
    let plain: ObservationRecord = raw().into();
    let bytes = encode_segment(std::slice::from_ref(&plain)).unwrap();
    assert_eq!(decode_segment(&bytes).unwrap(), [plain]);
    let mut missing = row(Some(1.0));
    missing.top_position_change = None;
    assert!(encode_segment(&[missing]).is_err());
    let mut no_metric = row(None);
    no_metric.metrics = Box::new([]);
    assert!(encode_segment(&[no_metric]).is_err());
}

#[test]
fn invalid_or_foreign_context_and_metric_fields_are_refused_before_encoding() {
    for case in 0..11 {
        let mut row = row(Some(1.0));
        match case {
            0 => {
                row.top_position_change
                    .as_mut()
                    .unwrap()
                    .application_ordinal = 0
            }
            1 => row.top_position_change.as_mut().unwrap().admitted_at_us = 0,
            2 => row.metrics[0].identity.metric = MetricId::GlobalAccountRatioChange,
            3 => row.metrics[0].identity.formula = FormulaId::OpenInterestChangeV1,
            4 => row.metrics[0].identity.unit = MeasurementUnit::Fraction,
            5 => row.metrics[0].identity.window_us += 1,
            6 => row.metrics[0].value = Some(f64::INFINITY),
            7 => row.metrics[0].value = Some(-2.0),
            8 => {
                row.global_account_change = Some(Box::new(crate::GlobalAccountRecordContext {
                    application_ordinal: 1,
                    admitted_at_us: 3_000_001,
                }))
            }
            9 => row.metrics[0].identity.metric = MetricId::TopTraderAccountRatioChange,
            _ => {
                row.top_account_change = Some(Box::new(crate::TopTraderAccountRecordContext {
                    application_ordinal: 1,
                    admitted_at_us: 3_000_001,
                }))
            }
        }
        assert!(
            encode_segment(&[row]).is_err(),
            "invalid F3 record case{case}"
        );
    }
    let mut foreign = row(Some(1.0));
    for family in [
        ObservationFamily::GlobalAccountRatio,
        ObservationFamily::TopTraderAccountRatio,
    ] {
        foreign.observation.header.family = family;
        assert!(encode_segment(&[foreign.clone()]).is_err());
    }
}

#[test]
fn malformed_duplicate_truncated_or_hidden_absent_suffixes_fail_closed() {
    let bytes = encode_segment(&[row(None)]).unwrap();
    let start = bytes.len() - 18;
    for end in start..bytes.len() {
        let mut cut = bytes[..end].to_vec();
        cut[8..12].copy_from_slice(&((end - 12) as u32).to_le_bytes());
        assert!(decode_segment(&cut).is_err());
    }
    for tag in [b"G1", b"T1", b"P2"] {
        let mut wrong = bytes.clone();
        wrong[start..start + 2].copy_from_slice(tag);
        assert!(decode_segment(&wrong).is_err());
    }
    let mut duplicate = bytes.clone();
    duplicate.extend_from_slice(&bytes[start..]);
    let length = (duplicate.len() - 12) as u32;
    duplicate[8..12].copy_from_slice(&length.to_le_bytes());
    assert!(decode_segment(&duplicate).is_err());
    let prefix = bytes.windows(2).position(|v| v == b"M1").unwrap();
    let value_at = prefix + 2 + 1 + 2 + 2 + 1 + MeasurementUnit::Ratio.code().len() + 8 + 1;
    for hidden in [1.0_f64.to_bits(), (-0.0_f64).to_bits()] {
        let mut wrong = bytes.clone();
        wrong[value_at..value_at + 8].copy_from_slice(&hidden.to_le_bytes());
        assert!(
            decode_segment(&wrong).is_err(),
            "absent values have canonical zero bits"
        );
    }
}

#[test]
fn optional_context_adds_only_one_word_to_the_record_envelope() {
    #[allow(dead_code)]
    struct Before {
        observation: TypedObservation,
        input_context: Option<Box<crate::RecordedInputContext>>,
        metrics: Box<[MetricSnapshot]>,
        reference: Option<Box<crate::ReferenceRecordContext>>,
        open_interest: Option<Box<crate::OpenInterestRecordContext>>,
        liquidation: Option<Box<crate::LiquidationRecordContext>>,
        global_account_change: Option<Box<crate::GlobalAccountRecordContext>>,
        top_account_change: Option<Box<crate::TopTraderAccountRecordContext>>,
    }
    assert_eq!(size_of::<TopTraderPositionRecordContext>(), 16);
    assert_eq!(
        size_of::<ObservationRecord>(),
        size_of::<Before>() + size_of::<usize>()
    );
}

#[test]
fn context_clock_and_metric_authority_must_agree_without_future_or_hidden_values() {
    for case in 0..5 {
        let mut record = row(Some(1.0));
        match case {
            0 => record.top_position_change.as_mut().unwrap().admitted_at_us += 1,
            1 => {
                record.top_position_change.as_mut().unwrap().admitted_at_us = 2_999_999;
                record.metrics[0].observed_at_us = 2_999_999;
            }
            2 => record.metrics[0].availability = ObservationAvailability::Unavailable,
            3 => record.metrics[0].value = None,
            _ => record.metrics[0]
                .limitations
                .insert(LimitationCode::CredentialUnavailable),
        }
        assert!(
            encode_segment(&[record]).is_err(),
            "invalid causal context/authority case{case}"
        );
    }
}
