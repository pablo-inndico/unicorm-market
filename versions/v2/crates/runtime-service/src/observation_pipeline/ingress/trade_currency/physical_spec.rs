use super::super::{TradeCurrency, TradeNamespace};
use super::*;
use v2_market_observation::*;
fn fact(spot: bool, compatibility: bool, epoch: u64) -> TypedObservation {
    let source = SourceIdentity::new(
        VenueId::Binance,
        if spot {
            MarketFamily::Spot
        } else {
            MarketFamily::UsdM
        },
        PairIdentity::new("BTCUSDT").unwrap(),
        if spot {
            SourceRoute::SpotPublicTrade
        } else {
            SourceRoute::FuturesPublicTrade
        },
        if compatibility {
            IdentityProvenance::CompatibilityRoute
        } else {
            IdentityProvenance::PayloadVerified
        },
        epoch,
        1,
        2,
    );
    Observation::new(
        ObservationHeader::new(
            DataClass::DirectMarketEvent,
            ObservationFamily::ExecutedTrade,
            ProviderSampleIdentity::new(source, 1, 1, 2).unwrap(),
            [],
        ),
        ObservationPayload::ExecutedTrade {
            side: TradeSide::Buy,
            price: 100.0,
            total_quantity: 1.0,
        },
    )
}
#[test]
fn physical_knowledge_never_commits_a_trade_and_spot_or_compatibility_stay_separate() {
    let control = TradeCurrency::default();
    for f in [
        fact(false, false, 7),
        fact(true, false, 3),
        fact(false, true, 1),
    ] {
        control.begin().commit(
            TradeNamespace::classify(f).unwrap(),
            f.header.sample.source.source_generation,
        );
    }
    assert!(control.market.observe(MarketFamily::UsdM, 8));
    let read = control.snapshot().unwrap();
    assert!(!read.authorizes_price_source(fact(false, false, 7).header.sample.source));
    assert!(read.authorizes_price_source(fact(true, false, 3).header.sample.source));
    assert!(read.authorizes_price_source(fact(false, true, 1).header.sample.source));
    assert_eq!(
        read.frontier(TradeNamespace::classify(fact(false, false, 7)).unwrap()),
        7
    );
    assert!(
        !control.can_admit(
            TradeNamespace::classify(fact(false, false, 7)).unwrap(),
            999
        ),
        "unproven future epoch cannot poison admission"
    );
}
#[test]
fn ordinary_trade_writer_does_not_invalidate_physical_read_or_repeat_callback() {
    let control = TradeCurrency::default();
    control.market.observe(MarketFamily::UsdM, 8);
    let writer = control.begin();
    let mut calls = 0;
    let (market, trade, value) = control.snapshot_with_market(|| {
        calls += 1;
        42
    });
    assert_eq!(market.unwrap().known(MarketFamily::UsdM), Some(8));
    assert!(trade.is_none());
    assert_eq!((calls, value), (1, 42));
    drop(writer);
}
#[test]
fn physical_writer_pressure_is_unknown_and_rows_never_wrap_or_alias() {
    let control = MarketEpochs::default();
    assert!(!control.observe(MarketFamily::Spot, 99));
    assert!(!control.observe(MarketFamily::UsdM, 0));
    assert!(control.observe(MarketFamily::UsdM, u64::MAX));
    assert!(control.observe(MarketFamily::CoinM, 1));
    assert!(!control.observe(MarketFamily::UsdM, 7));
    let write = control.fence.begin();
    assert!(control.snapshot_with(|| ()).0.is_none());
    drop(write);
    let read = control.snapshot_with(|| ()).0.unwrap();
    assert_eq!(
        (
            read.known(MarketFamily::UsdM),
            read.known(MarketFamily::CoinM)
        ),
        (Some(u64::MAX), Some(1))
    );
}
