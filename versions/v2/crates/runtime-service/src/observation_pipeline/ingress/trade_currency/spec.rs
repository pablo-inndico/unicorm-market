use super::*;
use v2_market_observation::*;

fn fact(
    market: MarketFamily,
    rich: bool,
    provenance: IdentityProvenance,
    generation: u64,
) -> TypedObservation {
    let source = SourceIdentity::new(
        VenueId::Binance,
        market,
        PairIdentity::new("BTCUSDT").unwrap(),
        if market == MarketFamily::Spot {
            SourceRoute::SpotPublicTrade
        } else {
            SourceRoute::FuturesPublicTrade
        },
        provenance,
        generation,
        1,
        2,
    );
    Observation::new(
        ObservationHeader::new(
            DataClass::DirectMarketEvent,
            ObservationFamily::ExecutedTrade,
            ProviderSampleIdentity::new(source, 1, 10, 11).unwrap(),
            [],
        ),
        if rich {
            ObservationPayload::ExecutedTradeRpi {
                side: TradeSide::Buy,
                buyer_is_maker: false,
                price: 10.0,
                total_quantity: 4.0,
                non_rpi_quantity: Some(3.0),
            }
        } else {
            ObservationPayload::ExecutedTrade {
                side: TradeSide::Buy,
                price: 10.0,
                total_quantity: 4.0,
            }
        },
    )
}

#[test]
fn compatibility_counters_are_independent_but_futures_payload_roles_cannot_escape_retirement() {
    let rich = fact(
        MarketFamily::UsdM,
        true,
        IdentityProvenance::PayloadVerified,
        2,
    );
    let spot = fact(
        MarketFamily::Spot,
        false,
        IdentityProvenance::CompatibilityRoute,
        1,
    );
    let compatibility = fact(
        MarketFamily::UsdM,
        false,
        IdentityProvenance::CompatibilityRoute,
        1,
    );
    let declared = fact(
        MarketFamily::UsdM,
        false,
        IdentityProvenance::RouteConfigured,
        1,
    );
    let c = TradeCurrency::default();
    let key = TradeNamespace::classify(rich).unwrap();
    {
        let _write = c.begin();
        c.commit(key, 2);
    }
    assert!(!c.can_admit(TradeNamespace::classify(declared).unwrap(), 1));
    assert!(c.can_admit(TradeNamespace::classify(spot).unwrap(), 1));
    assert!(c.can_admit(TradeNamespace::classify(compatibility).unwrap(), 1));
    let mut configured = rich;
    configured.header.sample.source.provenance = IdentityProvenance::RouteConfigured;
    assert_eq!(TradeNamespace::classify(configured), Some(key));
}

#[test]
fn failed_future_generation_loss_survives_acceptance_and_only_newer_matching_witness_recovers() {
    let mut f = fact(
        MarketFamily::UsdM,
        true,
        IdentityProvenance::PayloadVerified,
        1,
    );
    let key = TradeNamespace::classify(f).unwrap();
    let c = TradeCurrency::default();
    {
        let _write = c.begin();
        c.commit(key, 1);
        c.lose(key, 2);
    }
    assert_eq!(c.snapshot().unwrap().frontier(key), 1);
    assert!(!c.snapshot().unwrap().authorizes(Some(f)));
    {
        let _write = c.begin();
        c.commit(key, 2);
    }
    f.header.sample.source.source_generation = 2;
    assert!(!c.snapshot().unwrap().authorizes(Some(f)));
    {
        let _write = c.begin();
        c.commit(key, 3);
    }
    assert!(!c.snapshot().unwrap().authorizes(Some(f)));
    f.header.sample.source.source_generation = 3;
    assert!(c.snapshot().unwrap().authorizes(Some(f)));
}

#[test]
fn reader_never_owns_a_writer_lock_and_busy_snapshot_is_explicitly_unknown() {
    let c = TradeCurrency::default();
    let f = fact(
        MarketFamily::UsdM,
        true,
        IdentityProvenance::PayloadVerified,
        1,
    );
    let key = TradeNamespace::classify(f).unwrap();
    let first = c.begin();
    assert!(c.snapshot().is_none());
    {
        let _second = c.begin();
        c.commit(key, 1);
    }
    assert!(c.snapshot().is_none());
    drop(first);
    assert!(c.snapshot().unwrap().authorizes(Some(f)));
    let old_copy = c.snapshot().unwrap();
    {
        let _write = c.begin();
        c.lose(key, 1);
    }
    assert!(
        old_copy.authorizes(Some(f)),
        "immutable historical observation"
    );
    assert!(!c.snapshot().unwrap().authorizes(Some(f)));
}

#[test]
fn unknown_loss_and_revision_exhaustion_never_wrap_back_to_authority() {
    let c = TradeCurrency::default();
    {
        let _write = c.begin();
        c.lose_unknown();
    }
    assert!(!c.snapshot().unwrap().clean());
    c.fence.revision.store(u64::MAX, Ordering::SeqCst);
    {
        let _write = c.begin();
    }
    assert!(c.snapshot().is_none());
    assert_eq!(c.fence.revision.load(Ordering::SeqCst), u64::MAX);
    let exhausted = TradeCurrency::default();
    exhausted.fence.active.store(usize::MAX, Ordering::SeqCst);
    {
        let _write = exhausted.begin();
    }
    assert_eq!(exhausted.fence.active.load(Ordering::SeqCst), usize::MAX);
    assert!(exhausted.snapshot().is_none());
}

#[test]
fn all_eight_classifications_are_bounded_and_only_active_usdm_rich_authorizes_quantity() {
    let mut slots = std::collections::BTreeSet::new();
    for market in [MarketFamily::Spot, MarketFamily::UsdM, MarketFamily::CoinM] {
        for provenance in [
            IdentityProvenance::CompatibilityRoute,
            IdentityProvenance::RouteConfigured,
            IdentityProvenance::PayloadVerified,
        ] {
            for rich in [false, true] {
                let f = fact(market, rich, provenance, 1);
                let key = TradeNamespace::classify(f);
                let supported_shape = !rich
                    || (market != MarketFamily::Spot
                        && provenance != IdentityProvenance::CompatibilityRoute);
                assert_eq!(key.is_some(), supported_shape);
                if let Some(key) = key {
                    slots.insert(key.slot());
                    let c = TradeCurrency::default();
                    {
                        let _write = c.begin();
                        c.commit(key, 1);
                    }
                    assert_eq!(
                        c.snapshot().unwrap().authorizes(Some(f)),
                        rich && market == MarketFamily::UsdM
                    );
                }
            }
        }
    }
    assert_eq!(slots.len(), 8);
    assert!(std::mem::size_of::<TradeCurrency>() <= 512);
    assert!(std::mem::size_of::<TradeCurrencySnapshot>() <= 256);
    eprintln!(
        "currency_requested_bytes={} snapshot_bytes={}",
        std::mem::size_of::<TradeCurrency>(),
        std::mem::size_of::<TradeCurrencySnapshot>()
    );
}

#[test]
fn price_queries_compare_independent_frontiers_and_share_declared_futures_retirement() {
    let spot = fact(
        MarketFamily::Spot,
        false,
        IdentityProvenance::CompatibilityRoute,
        1,
    );
    let rich = fact(
        MarketFamily::UsdM,
        true,
        IdentityProvenance::PayloadVerified,
        2,
    );
    let declared = fact(
        MarketFamily::UsdM,
        false,
        IdentityProvenance::RouteConfigured,
        2,
    );
    let c = TradeCurrency::default();
    {
        let write = c.begin();
        write.commit(TradeNamespace::classify(spot).unwrap(), 1);
        write.commit(TradeNamespace::classify(rich).unwrap(), 2);
    }
    let before = c.snapshot().unwrap();
    assert!(before.authorizes_price_source(spot.header.sample.source));
    assert!(before.authorizes_price_source(declared.header.sample.source));
    let mut old = declared.header.sample.source;
    old.source_generation = 1;
    assert!(!before.authorizes_price_source(old));
    assert_eq!(
        c.snapshot(),
        Some(before),
        "price queries never update control"
    );
}

#[test]
fn price_queries_reject_non_price_routes_and_unsupported_market_units() {
    let f = fact(
        MarketFamily::UsdM,
        true,
        IdentityProvenance::PayloadVerified,
        1,
    );
    let c = TradeCurrency::default();
    {
        let write = c.begin();
        write.commit(TradeNamespace::classify(f).unwrap(), 1);
    }
    let mut source = f.header.sample.source;
    source.route = SourceRoute::MarkPrice;
    assert!(!c.snapshot().unwrap().authorizes_price_source(source));
    source.route = SourceRoute::FuturesPublicTrade;
    source.market_family = MarketFamily::CoinM;
    assert!(!c.snapshot().unwrap().authorizes_price_source(source));
}
