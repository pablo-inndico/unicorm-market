use crate::observation::{ObservationRecord, decode_segment, encode_segment};
use v2_market_observation::*;

fn legacy() -> ObservationRecord {
    let source = SourceIdentity::new(
        VenueId::Binance,
        MarketFamily::UsdM,
        PairIdentity::new("BTCUSDT").unwrap(),
        SourceRoute::ForcedLiquidation,
        IdentityProvenance::CompatibilityRoute,
        1,
        7,
        70,
    );
    Observation::new(
        ObservationHeader::new(
            DataClass::DirectMarketEvent,
            ObservationFamily::ForcedLiquidation,
            ProviderSampleIdentity::new(source, 1999, 1999, 2001).unwrap(),
            [LimitationCode::PartialProviderCoverage],
        ),
        ObservationPayload::ForcedLiquidation {
            side: TradeSide::Sell,
            price: 100.0,
            original_quantity: 3.0,
            filled_quantity: 1.0,
            partial_coverage: true,
        },
    )
    .into()
}
#[test]
fn actual_old_tag4_writer_golden_capture() {
    let bytes = encode_segment(&[legacy()]).unwrap();
    let expected = "56324f425330303166000000010000000100040001000200060003000742544355534454010000000000000007000000000000004600000000000000cf07000000000000cf07000000000000d107000000000000010200040200000000000059400000000000000840000000000000f03f01";
    assert_eq!(
        bytes.iter().map(|b| format!("{b:02x}")).collect::<String>(),
        expected
    );
    assert_eq!(decode_segment(&bytes).unwrap(), vec![legacy()]);
}

fn rich() -> ObservationRecord {
    use v2_market_observation::liquidation::*;
    let mut row = legacy();
    row.observation.header.sample.provider_sequence = 0;
    row.observation.header.sample.source.provenance = IdentityProvenance::PayloadVerified;
    row.observation.payload = ObservationPayload::ForcedLiquidationDetails(LiquidationDetails {
        instrument: LiquidationInstrument::new("BTCUSDT").unwrap(),
        side: LiquidationOrderSide::Sell,
        status: LiquidationOrderStatus::PartiallyFilled,
        quantity_unit: LiquidationQuantityUnit::BaseAsset,
        order_price: 100.0,
        average_price: 98.5,
        original_quantity: 3.0,
        last_filled_quantity: 0.25,
        filled_quantity: 1.0,
        trade_time_us: 1998,
    });
    row
}
#[test]
fn complete_new_record_preserves_every_raw_field_and_rejects_bad_header() {
    let row = rich();
    let bytes = encode_segment(&[row.clone()]).unwrap();
    assert_eq!(decode_segment(&bytes).unwrap(), vec![row.clone()]);
    let mut bad = row.clone();
    bad.observation.header.limitations = LimitationSet::default();
    assert!(encode_segment(&[bad]).is_err());
    let mut bad = row.clone();
    bad.observation.header.sample.provider_sequence = 1998;
    assert!(encode_segment(&[bad]).is_err());
    let mut bad = bytes.clone();
    bad.truncate(bad.len() - 1);
    assert!(decode_segment(&bad).is_err());
    // Tag4 old and tag12 new encoders share unchanged outer framing.
    let payload_start = bytes.windows(2).position(|b| b == [12, 1]).unwrap();
    for (offset, value) in [(1, 2), (2, 3), (3, 8), (4, 3)] {
        let mut bad = bytes.clone();
        bad[payload_start + offset] = value;
        assert!(
            decode_segment(&bad).is_err(),
            "invalid scalar offset {offset}"
        );
    }
}

#[test]
fn encoder_refuses_header_versions_that_the_reader_cannot_restore() {
    for version in [0, 2, u32::MAX] {
        let mut row = rich();
        row.observation.header.schema_version = version;
        assert!(
            encode_segment(&[row]).is_err(),
            "encoder accepted unsupported schema {version}"
        );
    }
}
