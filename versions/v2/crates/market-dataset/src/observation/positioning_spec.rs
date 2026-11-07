use crate::observation::{ObservationRecord, decode_segment, encode_segment};
use v2_market_observation::{
    DataClass, IdentityProvenance, MarketFamily, Observation, ObservationFamily, ObservationHeader,
    ObservationPayload, PairIdentity, ProviderSampleIdentity, SourceIdentity, SourceRoute, VenueId,
    positioning::{GLOBAL_ACCOUNT_PERIOD_US as P, GlobalAccountRatioDetails},
};
fn legacy() -> ObservationRecord {
    let source = SourceIdentity::new(
        VenueId::Binance,
        MarketFamily::UsdM,
        PairIdentity::new("BTCUSDT").unwrap(),
        SourceRoute::GlobalAccountRatio,
        IdentityProvenance::PayloadVerified,
        1,
        7,
        11,
    );
    Observation::new(
        ObservationHeader::new(
            DataClass::ProviderAggregateSample,
            ObservationFamily::GlobalAccountRatio,
            ProviderSampleIdentity::new(source, 0, P, P + 20).unwrap(),
            [],
        ),
        ObservationPayload::GlobalAccountRatioDetails(GlobalAccountRatioDetails {
            long_short_ratio: 4.0,
            long_account_fraction: 0.4,
            short_account_fraction: 0.6,
            period_us: P,
            period_end_us: P,
            request_started_us: P + 10,
            request_sequence: 1,
        }),
    )
    .into()
}
#[test]
fn freeze_legacy_global_account_record_bytes_before_g1_evolution() {
    let row = legacy();
    let bytes = encode_segment(std::slice::from_ref(&row)).unwrap();
    assert_eq!(decode_segment(&bytes).unwrap(), [row]);
    let hexadecimal: String = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
    const FROZEN: &str = "56324f4253303031830000000100000002000700010002000b0002000742544355534454010000000000000007000000000000000b00000000000000000000000000000000a3e1110000000014a3e11100000000000e0100a3e1110000000000a3e111000000000aa3e11100000000010000000000000000000000000010409a9999999999d93f333333333333e33f";
    assert_eq!(hexadecimal, FROZEN);
}

fn recorded(value: f64) -> ObservationRecord {
    let metric = v2_market_observation::MetricSnapshot {
        identity: v2_market_observation::MetricIdentity::new(
            v2_market_observation::MetricId::GlobalAccountRatioChange,
            v2_market_observation::FormulaId::RatioChangeV1,
            v2_runtime_core::MeasurementUnit::Ratio,
            P,
        )
        .unwrap(),
        value: Some(value),
        observed_at_us: P + 30,
        availability: v2_market_observation::ObservationAvailability::Authoritative,
        limitations: v2_market_observation::LimitationSet::default(),
    };
    ObservationRecord::with_global_account(
        legacy().observation,
        metric,
        super::GlobalAccountRecordContext {
            application_ordinal: 7,
            admitted_at_us: P + 30,
        },
    )
}
#[test]
fn g1_roundtrip_preserves_signed_unbounded_ratio_and_exact_large_u64_order() {
    for value in [-1.0, 0.0, 1.0, 3.0] {
        let mut row = recorded(value);
        row.global_account_change
            .as_mut()
            .unwrap()
            .application_ordinal = (1u64 << 53) + 7;
        let wire = encode_segment(std::slice::from_ref(&row)).unwrap();
        let decoded = decode_segment(&wire).unwrap();
        assert_eq!(decoded, [row.clone()]);
        assert_eq!(
            decoded[0].metrics[0].value.unwrap().to_bits(),
            value.to_bits()
        );
        assert_eq!(
            decoded[0]
                .global_account_change
                .as_ref()
                .unwrap()
                .application_ordinal,
            (1u64 << 53) + 7
        );
    }
    assert_eq!(std::mem::size_of::<super::GlobalAccountRecordContext>(), 16);
    assert_eq!(
        std::mem::size_of::<Option<Box<super::GlobalAccountRecordContext>>>(),
        std::mem::size_of::<usize>()
    );
}
#[test]
fn g1_and_one_metric_are_mandatory_together_but_legacy_empty_remains_valid() {
    let mut missing_context = recorded(3.0);
    missing_context.global_account_change = None;
    assert!(encode_segment(&[missing_context]).is_err());
    let mut missing_metric = recorded(3.0);
    missing_metric.metrics = Box::new([]);
    assert!(encode_segment(&[missing_metric]).is_err());
    let mut duplicate = recorded(3.0);
    duplicate.metrics = vec![duplicate.metrics[0]; 2].into_boxed_slice();
    assert!(encode_segment(&[duplicate]).is_err());
    assert!(encode_segment(&[legacy()]).is_ok());
}
#[test]
fn g1_rejects_wrong_identity_units_window_clocks_ordinal_and_numeric_authority() {
    use v2_market_observation::{FormulaId, MetricId, ObservationAvailability as A};
    for case in 0..10 {
        let mut row = recorded(3.0);
        match case {
            0 => {
                row.global_account_change
                    .as_mut()
                    .unwrap()
                    .application_ordinal = 0
            }
            1 => row.global_account_change.as_mut().unwrap().admitted_at_us += 1,
            2 => row.metrics[0].observed_at_us = P + 19,
            3 => row.metrics[0].identity.metric = MetricId::OpenInterestChange,
            4 => row.metrics[0].identity.formula = FormulaId::OpenInterestChangeV1,
            5 => row.metrics[0].identity.unit = v2_runtime_core::MeasurementUnit::Fraction,
            6 => row.metrics[0].identity.window_us += 1,
            7 => row.metrics[0].value = Some(-2.0),
            8 => row.metrics[0].value = Some(f64::NAN),
            _ => row.metrics[0].availability = A::Unavailable,
        }
        assert!(encode_segment(&[row]).is_err(), "invalid G1 case {case}");
    }
}
#[test]
fn g1_unknown_truncated_and_duplicate_suffixes_fail_closed() {
    let wire = encode_segment(&[recorded(3.0)]).unwrap();
    assert_eq!(&wire[wire.len() - 18..wire.len() - 16], b"G1");
    let mut unknown = wire.clone();
    let magic = unknown.len() - 17;
    unknown[magic] = b'2';
    assert!(decode_segment(&unknown).is_err());
    assert!(decode_segment(&wire[..wire.len() - 1]).is_err());
    let mut duplicate = wire.clone();
    duplicate.extend_from_slice(&wire[wire.len() - 18..]);
    let length = u32::from_le_bytes(wire[8..12].try_into().unwrap()) + 18;
    duplicate[8..12].copy_from_slice(&length.to_le_bytes());
    assert!(decode_segment(&duplicate).is_err());
}

#[test]
fn g1_absent_metric_cannot_hide_noncanonical_value_bits() {
    let mut row = recorded(3.0);
    row.metrics[0].value = None;
    row.metrics[0].availability = v2_market_observation::ObservationAvailability::Unavailable;
    let mut wire = encode_segment(&[row]).unwrap();
    let legacy_len = encode_segment(&[legacy()]).unwrap().len();
    let value_offset = legacy_len + 3 + 2 + 2 + 1 + "ratio".len() + 8 + 1;
    assert_eq!(&wire[value_offset..value_offset + 8], &0u64.to_le_bytes());
    wire[value_offset] = 1;
    assert!(decode_segment(&wire).is_err());
}
