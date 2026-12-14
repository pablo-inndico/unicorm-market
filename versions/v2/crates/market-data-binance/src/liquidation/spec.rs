use super::*;
use crate::{
    AdapterConfig, SourceProvenanceAuthority, parse_event_with_companion, parse_event_with_source,
};
use serde_json::{Value, json};
use v2_runtime_core::{InstrumentGrid, MarketEvent};

#[test]
fn companion_layout_has_a_fixed_shared_queue_charge_even_when_absent() {
    println!(
        "LIQUIDATION_LAYOUT=envelope_bytes={};companion_bytes={};optional_companion_bytes={};rejection_bytes={}",
        std::mem::size_of::<crate::ParsedFuturesEvent>(),
        std::mem::size_of::<LiquidationCompanion>(),
        std::mem::size_of::<Option<LiquidationCompanionDisposition>>(),
        std::mem::size_of::<LiquidationRejectionBoundary>()
    );
    // Fixed total charge includes captured mark context and original time evidence.
    // Native-time acceptance already measured 776; the liquidation portion stays 152.
    assert_eq!(std::mem::size_of::<crate::ParsedFuturesEvent>(), 776);
    assert_eq!(
        std::mem::size_of::<Option<LiquidationCompanionDisposition>>(),
        152
    );
}

fn payload() -> Value {
    json!({"e":"forceOrder","E":2000,"o":{"s":"BTCUSDT","S":"SELL",
        "p":"100","q":"3","z":"1","l":"0.25","ap":"98.5",
        "X":"PARTIALLY_FILLED","T":1999}})
}
fn parse(data: &Value, config: &AdapterConfig) -> crate::ParsedFuturesEvent {
    let raw = data.to_string();
    let authority =
        SourceProvenanceAuthority::new(config.source_revision, config.source_fingerprint);
    let actual = parse_event_with_companion(
        &raw,
        2_001_000,
        config,
        3,
        InstrumentGrid::decimal_atoms(),
        &authority,
    )
    .unwrap()
    .unwrap();
    let old = parse_event_with_source(
        &raw,
        2_001_000,
        config.source_revision,
        config.source_fingerprint,
    )
    .unwrap()
    .unwrap();
    // Numeric bits also characterize NaNs admitted by the frozen legacy parser.
    if let (MarketEvent::Liquidation(a), MarketEvent::Liquidation(b)) = (&actual.event, &old) {
        assert_eq!(a.source, b.source);
        assert_eq!((a.side, a.partial_coverage), (b.side, b.partial_coverage));
        assert_eq!(
            [
                a.price.to_bits(),
                a.original_quantity.to_bits(),
                a.filled_quantity.to_bits()
            ],
            [
                b.price.to_bits(),
                b.original_quantity.to_bits(),
                b.filled_quantity.to_bits()
            ]
        );
    } else {
        assert_eq!(actual.event, old);
    }
    actual
}
fn available(event: crate::ParsedFuturesEvent) -> LiquidationCompanion {
    match event.liquidation {
        Some(LiquidationCompanionDisposition::Available(value)) => value,
        other => panic!("expected rich liquidation, got {other:?}"),
    }
}
fn rejected(data: &Value, reason: LiquidationRejection) {
    let config = AdapterConfig::btcusdt_market();
    let Some(LiquidationCompanionDisposition::Rejected(value)) = parse(data, &config).liquidation
    else {
        panic!("expected typed companion refusal: {reason:?}");
    };
    assert_eq!(value.reason, reason);
    assert_eq!(value.symbol.unwrap().as_str(), config.symbol);
    assert_eq!(value.pair.unwrap().as_str(), config.pair);
    assert_eq!(
        (value.source_revision, value.source_fingerprint),
        (config.source_revision, config.source_fingerprint)
    );
    assert_eq!(
        (value.source_generation, value.receive_time_us),
        (3, 2_001_000)
    );
}

#[test]
fn provider_fields_are_distinct_canonical_and_permanently_partial() {
    let c = available(parse(&payload(), &AdapterConfig::btcusdt_market()));
    assert_eq!((c.order_price, c.average_price), (100.0, 98.5));
    assert_eq!(
        (
            c.original_quantity,
            c.filled_quantity,
            c.last_filled_quantity
        ),
        (3.0, 1.0, 0.25)
    );
    assert_eq!(
        (c.event_time_us, c.trade_time_us, c.receive_time_us),
        (2_000_000, 1_999_000, 2_001_000)
    );
    assert_eq!(
        (c.side, c.status),
        (LiquidationSide::Sell, LiquidationStatus::PartiallyFilled)
    );
    assert_eq!(c.quantity_unit, LiquidationQuantityUnit::BaseAsset);
    assert_eq!(c.market_family, FuturesMarketFamily::UsdM);
    assert!(c.payload_identity_missing && c.partial_coverage());
    assert_eq!(c.provider_window_us(), 1_000_000);
}

#[test]
fn coin_m_instrument_pair_unit_and_buy_side_do_not_alias_usd_m() {
    let mut config = AdapterConfig::btcusdt_market();
    config.market_family = FuturesMarketFamily::CoinM;
    config.symbol = "BTCUSD_PERP".to_owned();
    config.pair = "BTCUSD".to_owned();
    let mut p = payload();
    p["o"]["s"] = json!(config.symbol);
    p["o"]["ps"] = json!(config.pair);
    p["o"]["st"] = json!(2);
    p["o"]["S"] = json!("BUY");
    let c = available(parse(&p, &config));
    assert_eq!(c.symbol.as_str(), "BTCUSD_PERP");
    assert_eq!(c.pair.as_str(), "BTCUSD");
    assert_eq!(c.quantity_unit, LiquidationQuantityUnit::Contracts);
    assert_eq!(c.market_family, FuturesMarketFamily::CoinM);
    assert_eq!(c.side, LiquidationSide::Buy);
    assert!(!c.payload_identity_missing);
    assert!(LiquidationSymbol::new(&"A".repeat(33)).is_none());
    assert!(LiquidationSymbol::new("btcusdt").is_none());
}

#[test]
fn malformed_rich_values_never_change_the_legacy_event() {
    for (field, value, reason) in [
        ("ap", "NaN", LiquidationRejection::InvalidPrice),
        ("ap", "-1", LiquidationRejection::InvalidPrice),
        ("ap", "0", LiquidationRejection::InvalidPrice),
        ("S", "BAD", LiquidationRejection::InvalidSide),
        ("X", "UNKNOWN", LiquidationRejection::InvalidStatus),
        ("q", "NaN", LiquidationRejection::InvalidQuantity),
        ("q", "0", LiquidationRejection::InvalidQuantity),
        ("z", "4", LiquidationRejection::InvalidQuantity),
        ("l", "2", LiquidationRejection::InvalidQuantity),
        ("l", "-1", LiquidationRejection::InvalidQuantity),
        ("l", "inf", LiquidationRejection::InvalidQuantity),
    ] {
        let mut p = payload();
        p["o"][field] = json!(value);
        rejected(&p, reason);
    }
    for field in ["ap", "l", "X"] {
        let mut p = payload();
        p["o"].as_object_mut().unwrap().remove(field);
        rejected(
            &p,
            match field {
                "ap" => LiquidationRejection::InvalidPrice,
                "l" => LiquidationRejection::InvalidQuantity,
                _ => LiquidationRejection::InvalidStatus,
            },
        );
    }
}

#[test]
fn zero_filled_quantity_keeps_zero_average_without_inventing_execution() {
    let mut p = payload();
    for field in ["ap", "l", "z"] {
        p["o"][field] = json!("0");
    }
    p["o"]["X"] = json!("NEW");
    let c = available(parse(&p, &AdapterConfig::btcusdt_market()));
    assert_eq!((c.average_price, c.filled_quantity), (0.0, 0.0));
    assert_eq!(c.status, LiquidationStatus::New);
}

#[test]
fn rich_times_require_provider_fields_and_causality_without_local_fallback() {
    for (root, field) in [(true, "E"), (false, "T")] {
        let mut p = payload();
        let target = if root { &mut p } else { &mut p["o"] };
        target.as_object_mut().unwrap().remove(field);
        rejected(&p, LiquidationRejection::InvalidTime);
    }
    for (root, field, value) in [(true, "E", 2002), (false, "T", 2001), (false, "T", 0)] {
        let mut p = payload();
        if root {
            p[field] = json!(value);
        } else {
            p["o"][field] = json!(value);
        }
        rejected(&p, LiquidationRejection::InvalidTime);
    }
}

#[test]
fn every_supplied_pair_and_family_must_match_the_configured_source() {
    for (root, field, value) in [
        (true, "st", json!(2)),
        (false, "st", json!(2)),
        (true, "ps", json!("ETHUSDT")),
        (false, "ps", json!("ETHUSDT")),
        (false, "s", json!("ETHUSDT")),
        (false, "ps", json!(123)),
        (true, "st", json!("1")),
    ] {
        let mut p = payload();
        if root {
            p[field] = value;
        } else {
            p["o"][field] = value;
        }
        rejected(&p, LiquidationRejection::IdentityMismatch);
    }
}

#[test]
fn unrelated_events_have_no_liquidation_companion() {
    let p = json!({"e":"aggTrade","E":2000,"s":"BTCUSDT","a":91,"p":"100","q":"2","m":false});
    assert!(
        parse(&p, &AdapterConfig::btcusdt_market())
            .liquidation
            .is_none()
    );
}

#[test]
fn concurrent_rotation_uses_the_same_provenance_sample_as_the_legacy_event() {
    std::thread::scope(|scope| {
        let authority = SourceProvenanceAuthority::new(0, !0);
        let writer = authority.clone();
        scope.spawn(move || {
            for revision in 1..20_000 {
                writer.update(revision, !revision);
            }
        });
        for _ in 0..10_000 {
            let p = parse_event_with_companion(
                &payload().to_string(),
                2_001_000,
                &AdapterConfig::btcusdt_market(),
                3,
                InstrumentGrid::decimal_atoms(),
                &authority,
            )
            .unwrap()
            .unwrap();
            let MarketEvent::Liquidation(ref event) = p.event else {
                panic!("legacy liquidation");
            };
            let expected = (
                event.source.source_revision,
                event.source.source_fingerprint,
            );
            let c = available(p);
            assert_eq!((c.source_revision, c.source_fingerprint), expected);
            assert_eq!(c.source_fingerprint, !c.source_revision);
        }
    });
}
