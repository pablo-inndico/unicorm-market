use super::*;
use crate::ObservationRecord;
use crate::observation::record::{decode_segment, encode_segment};
use v2_market_observation::*;
const GLOBAL: &[u8] = &[
    86, 50, 79, 66, 83, 48, 48, 49, 131, 0, 0, 0, 1, 0, 0, 0, 2, 0, 9, 0, 1, 0, 2, 0, 13, 0, 2, 0,
    7, 66, 84, 67, 85, 83, 68, 84, 3, 0, 0, 0, 0, 0, 0, 0, 7, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
    0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 64, 66, 15, 0, 0, 0, 0, 0, 192, 198, 45, 0, 0, 0, 0, 0, 0, 18,
    1, 0, 163, 225, 17, 0, 0, 0, 0, 64, 66, 15, 0, 0, 0, 0, 0, 128, 132, 30, 0, 0, 0, 0, 0, 7, 0,
    0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 4, 64, 154, 153, 153, 153, 153, 153, 201, 63, 154, 153,
    153, 153, 153, 153, 217, 63,
];
const ACCOUNT: &[u8] = &[
    86, 50, 79, 66, 83, 48, 48, 49, 131, 0, 0, 0, 1, 0, 0, 0, 2, 0, 8, 0, 1, 0, 2, 0, 12, 0, 2, 0,
    7, 66, 84, 67, 85, 83, 68, 84, 3, 0, 0, 0, 0, 0, 0, 0, 7, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
    0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 64, 66, 15, 0, 0, 0, 0, 0, 192, 198, 45, 0, 0, 0, 0, 0, 0, 16,
    1, 0, 163, 225, 17, 0, 0, 0, 0, 64, 66, 15, 0, 0, 0, 0, 0, 128, 132, 30, 0, 0, 0, 0, 0, 7, 0,
    0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 4, 64, 154, 153, 153, 153, 153, 153, 201, 63, 154, 153,
    153, 153, 153, 153, 217, 63,
];
const LEGACY: &[u8] = &[
    86, 50, 79, 66, 83, 48, 48, 49, 91, 0, 0, 0, 1, 0, 0, 0, 1, 0, 1, 0, 1, 0, 2, 0, 1, 0, 2, 0, 7,
    66, 84, 67, 85, 83, 68, 84, 3, 0, 0, 0, 0, 0, 0, 0, 7, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
    0, 0, 5, 0, 0, 0, 0, 0, 0, 0, 64, 66, 15, 0, 0, 0, 0, 0, 192, 198, 45, 0, 0, 0, 0, 0, 0, 1, 1,
    0, 0, 0, 0, 0, 0, 89, 64, 154, 153, 153, 153, 153, 153, 185, 63,
];
const RAW: &[u8] = &[
    18, 1, 0, 163, 225, 17, 0, 0, 0, 0, 64, 66, 15, 0, 0, 0, 0, 0, 128, 132, 30, 0, 0, 0, 0, 0, 7,
    0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 4, 64, 154, 153, 153, 153, 153, 153, 201, 63, 154, 153,
    153, 153, 153, 153, 217, 63,
];

fn item() -> TypedObservation {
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
fn ordinal(row: &ObservationRecord) -> u64 {
    let ObservationPayload::TopTraderPositionRatioDetails(v) = row.observation.payload else {
        panic!("global row");
    };
    v.request_sequence
}
#[test]
fn raw_tag18_literal_and_complete_record_round_trip_keep_all_provider_identity() {
    let row = ObservationRecord::from(item());
    assert_eq!(encode_segment(std::slice::from_ref(&row)).unwrap(), GLOBAL);
    let decoded = decode_segment(GLOBAL).unwrap();
    assert_eq!(decoded, vec![row]);
    assert_eq!(ordinal(&decoded[0]), 7);
    let mut output = Vec::new();
    let ObservationPayload::TopTraderPositionRatioDetails(v) = item().payload else {
        unreachable!()
    };
    encode(&mut output, v);
    assert_eq!(output, RAW);
}
#[test]
fn native_sequence_is_unreported_and_equal_time_request_ordinals_are_distinct_order_keys() {
    let a = ObservationRecord::from(item());
    let mut b = a.clone();
    let ObservationPayload::TopTraderPositionRatioDetails(ref mut v) = b.observation.payload else {
        unreachable!()
    };
    v.request_sequence = 8;
    assert_eq!(a.observation.header.sample.provider_sequence, 0);
    assert!(a.causal_order() < b.causal_order());
    let bytes = encode_segment(&[b.clone(), a.clone()]).unwrap();
    assert_eq!(decode_segment(&bytes).unwrap(), vec![b, a]);
}
#[test]
fn ieee_bits_and_zero_are_preserved_and_no_foreign_metric_or_context_is_installed() {
    let mut raw = item();
    let ObservationPayload::TopTraderPositionRatioDetails(ref mut v) = raw.payload else {
        unreachable!()
    };
    v.long_short_ratio = -0.0;
    let decoded = decode_segment(&encode_segment(&[raw.into()]).unwrap()).unwrap();
    let ObservationPayload::TopTraderPositionRatioDetails(v) = decoded[0].observation.payload
    else {
        unreachable!()
    };
    assert_eq!(v.long_short_ratio.to_bits(), (-0.0_f64).to_bits());
    let metric = MetricSnapshot {
        identity: MetricIdentity::new(
            MetricId::RpiExecutedShare,
            FormulaId::RpiExecutedShareV2,
            CanonicalUnit::Fraction,
            300_000_000,
        )
        .unwrap(),
        value: Some(0.5),
        observed_at_us: 3_000_000,
        availability: ObservationAvailability::Authoritative,
        limitations: LimitationSet::default(),
    };
    assert!(encode_segment(&[ObservationRecord::with_metrics(item(), vec![metric])]).is_err());
    let context = crate::ReferenceRecordContext::new(
        ReferenceAdmission::new(3_000_001, 1).unwrap(),
        900_000_000,
        20,
    );
    assert!(encode_segment(&[ObservationRecord::with_reference(item(), context)]).is_err());
}
#[test]
fn both_full_record_boundaries_refuse_forged_headers_invalid_values_and_wire_versions() {
    for mutate in 0..6 {
        let mut observation = item();
        match mutate {
            0 => observation.header.sample.provider_sequence = 7,
            1 => observation.header.sample.source.route = SourceRoute::GlobalAccountRatio,
            2 => observation.header.sample.source.market_family = MarketFamily::CoinM,
            3 => {
                observation.header.sample.source.provenance = IdentityProvenance::CompatibilityRoute
            }
            4 => observation.header.schema_version += 1,
            _ => observation.header.data_class = DataClass::QualityMetadata,
        }
        assert!(encode_segment(&[observation.into()]).is_err());
    }
    for (offset, value) in [
        (60, 7),
        (95, 1_000_001),
        (111, 0),
        (87, 1),
        (119, f64::NAN.to_bits()),
    ] {
        let mut bytes = GLOBAL.to_vec();
        bytes[offset..offset + 8].copy_from_slice(&value.to_le_bytes());
        assert!(decode_segment(&bytes).is_err());
    }
    let mut future = GLOBAL.to_vec();
    future[86] = 2;
    assert!(decode_segment(&future).is_err());
    for end in 86..GLOBAL.len() {
        assert!(decode_segment(&GLOBAL[..end]).is_err());
    }
    let mut extra = GLOBAL.to_vec();
    extra.push(0);
    let size = (extra.len() - 12) as u32;
    extra[8..12].copy_from_slice(&size.to_le_bytes());
    assert!(decode_segment(&extra).is_err());
}
#[test]
fn legacy_tag1_bytes_and_sequence_ordering_are_unchanged() {
    let account = decode_segment(ACCOUNT).unwrap();
    assert_eq!(encode_segment(&account).unwrap(), ACCOUNT);
    assert_eq!(
        account[0].observation.header.family,
        ObservationFamily::TopTraderAccountRatio
    );
    let old = decode_segment(LEGACY).unwrap();
    assert_eq!(old.len(), 1);
    assert_eq!(old[0].ordering_ordinal(), 5);
    assert_eq!(encode_segment(&old).unwrap(), LEGACY);
}
