use super::*;
use crate::*;
fn input() -> TypedObservation {
    let source = SourceIdentity::new(
        VenueId::Binance,
        MarketFamily::UsdM,
        PairIdentity::new("BTCUSDT").unwrap(),
        SourceRoute::FuturesPublicTrade,
        IdentityProvenance::PayloadVerified,
        7,
        1,
        2,
    );
    Observation::new(
        ObservationHeader::new(
            DataClass::DirectMarketEvent,
            ObservationFamily::ExecutedTrade,
            ProviderSampleIdentity::new(source, 5, 100, 200).unwrap(),
            [LimitationCode::ProviderAggregatedExecution],
        ),
        ObservationPayload::ExecutedTradeRpi {
            side: TradeSide::Buy,
            buyer_is_maker: false,
            price: 101.0,
            total_quantity: 2.0,
            non_rpi_quantity: Some(1.5),
        },
    )
}
#[test]
fn public_trade_fact_retains_exact_input_and_never_calculates_a_missing_field() {
    let raw = input();
    let fact = ProviderTradeFact::try_from(raw).unwrap();
    assert_eq!(fact.observation(), &raw);
    assert_eq!(fact.quantity_unit(), TradeQuantityUnit::BaseAsset);
    let mut missing = raw;
    if let ObservationPayload::ExecutedTradeRpi {
        non_rpi_quantity, ..
    } = &mut missing.payload
    {
        *non_rpi_quantity = None;
    }
    assert_eq!(
        ProviderTradeFact::try_from(missing).unwrap().observation(),
        &missing
    );
}
#[test]
fn public_trade_fact_rejects_bad_contract_or_numbers_and_leaves_coinm_units_unverified() {
    let raw = input();
    let mut wrong = raw;
    wrong.header.family = ObservationFamily::ReferencePrice;
    assert_eq!(
        ProviderTradeFact::try_from(wrong),
        Err(TradeFactError::WrongContract)
    );
    let mut bad = raw;
    if let ObservationPayload::ExecutedTradeRpi { price, .. } = &mut bad.payload {
        *price = f64::NAN;
    }
    assert_eq!(
        ProviderTradeFact::try_from(bad),
        Err(TradeFactError::InvalidValue)
    );
    let mut coin = raw;
    coin.header.sample.source.market_family = MarketFamily::CoinM;
    let fact = ProviderTradeFact::try_from(coin).unwrap();
    assert_eq!(fact.quantity_unit(), TradeQuantityUnit::ProviderUnverified);
    assert_eq!(fact.observation(), &coin);
}
