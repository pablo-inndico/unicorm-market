use crate::{liquidation::*, *};

pub(crate) fn fact() -> (LiquidationDetails, ObservationHeader) {
    let d = LiquidationDetails {
        instrument: LiquidationInstrument::new("BTCUSDT").unwrap(),
        side: LiquidationOrderSide::Sell,
        status: LiquidationOrderStatus::PartiallyFilled,
        quantity_unit: LiquidationQuantityUnit::BaseAsset,
        order_price: 100.0,
        average_price: 98.5,
        original_quantity: 3.0,
        last_filled_quantity: 0.25,
        filled_quantity: 1.0,
        trade_time_us: 1999,
    };
    let s = SourceIdentity::new(
        VenueId::Binance,
        MarketFamily::UsdM,
        PairIdentity::new("BTCUSDT").unwrap(),
        SourceRoute::ForcedLiquidation,
        IdentityProvenance::RouteConfigured,
        3,
        7,
        70,
    );
    (
        d,
        ObservationHeader::new(
            DataClass::DirectMarketEvent,
            ObservationFamily::ForcedLiquidation,
            ProviderSampleIdentity::new(s, 0, 2000, 2001).unwrap(),
            [
                LimitationCode::PartialProviderCoverage,
                LimitationCode::PayloadIdentityMissing,
            ],
        ),
    )
}
#[test]
fn valid_fact_keeps_cumulative_fields_unreported_sequence_and_partialness() {
    let (d, h) = fact();
    assert!(d.is_valid());
    assert!(d.matches_header(&h));
    assert_eq!(h.sample.provider_sequence, 0);
    assert_ne!(d.average_price.to_bits(), d.order_price.to_bits());
}
#[test]
fn field_and_header_corruption_cannot_fabricate_a_valid_snapshot() {
    let (d, h) = fact();
    for n in 0..9 {
        let (mut bad, mut header) = (d, h);
        match n {
            0 => bad.average_price = f64::NAN,
            1 => bad.filled_quantity = 4.0,
            2 => bad.last_filled_quantity = 2.0,
            3 => bad.trade_time_us = 2001,
            4 => header.sample.provider_sequence = 1999,
            5 => header.limitations = LimitationSet::default(),
            6 => bad.quantity_unit = LiquidationQuantityUnit::Contracts,
            7 => bad.instrument = LiquidationInstrument::new("ETHUSDT").unwrap(),
            _ => header.sample.source.provenance = IdentityProvenance::CompatibilityRoute,
        }
        assert!(!bad.matches_header(&header), "mutation {n}");
    }
}
#[test]
fn coin_contracts_and_unfilled_zero_average_have_explicit_shape() {
    let (mut d, mut h) = fact();
    d.average_price = 0.0;
    d.filled_quantity = 0.0;
    d.last_filled_quantity = 0.0;
    assert!(d.matches_header(&h));
    d.instrument = LiquidationInstrument::new("BTCUSD_PERP").unwrap();
    d.quantity_unit = LiquidationQuantityUnit::Contracts;
    h.sample.source.market_family = MarketFamily::CoinM;
    h.sample.source.pair = PairIdentity::new("BTCUSD").unwrap();
    assert!(
        d.matches_header(&h),
        "pure contract preserves contracts; runtime independently restricts USD-M"
    );
    for code in 1..=7 {
        assert_eq!(
            LiquidationOrderStatus::from_code(code).unwrap().code(),
            code
        );
    }
    assert!(LiquidationOrderStatus::from_code(8).is_err());
    assert!(LiquidationQuantityUnit::from_code(3).is_err());
    assert!(LiquidationOrderSide::from_code(3).is_err());
}

#[test]
fn unsupported_header_versions_are_not_eligible_raw_facts() {
    let (d, h) = fact();
    for version in [0, 2, u32::MAX] {
        let mut h = h;
        h.schema_version = version;
        assert!(!d.matches_header(&h), "unsupported header schema {version}");
    }
}
