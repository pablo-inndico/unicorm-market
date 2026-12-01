//! Original configured socket route must survive every existing projection outcome.
use crate::{AdapterConfig, FuturesStreamRoute, ParsedFuturesEvent, SourceProvenanceAuthority};
use v2_runtime_core::InstrumentGrid;

fn parsed(raw: &serde_json::Value, route: FuturesStreamRoute) -> ParsedFuturesEvent {
    let mut config = AdapterConfig::btcusdt_market();
    config.route = route;
    config.source_revision = 5;
    config.source_fingerprint = 9;
    crate::parse_event_with_companion(
        &raw.to_string(),
        5_000,
        &config,
        7,
        InstrumentGrid::decimal_atoms(),
        &SourceProvenanceAuthority::new(5, 9),
    )
    .unwrap()
    .unwrap()
}
#[test]
fn captured_trade_route_distinguishes_market_from_public_for_available_and_rejected_contexts() {
    use crate::AggregateTradeCompanionDisposition::{Available, Rejected};
    let mut distinctions = [false; 2];
    for (index, rejected) in [false, true].into_iter().enumerate() {
        let mut raw: serde_json::Value = serde_json::from_str(include_str!(
            "../../../fixtures/binance/joint-credentials/trade.json"
        ))
        .unwrap();
        if rejected {
            raw["nq"] = serde_json::json!("3");
        }
        let market = parsed(&raw, FuturesStreamRoute::Market);
        let public = parsed(&raw, FuturesStreamRoute::Public);
        assert_eq!(
            market.event, public.event,
            "canonical values/clocks are route-independent"
        );
        assert!(
            matches!(
                (market.companion, public.companion),
                (Rejected(_), Rejected(_))
            ) == rejected
        );
        assert!(
            matches!(
                (market.companion, public.companion),
                (Available(_), Available(_))
            ) != rejected
        );
        distinctions[index] = market.companion != public.companion;
    }
    assert_eq!(
        distinctions,
        [true, true],
        "captured trade route was lost on Available or Rejected projection"
    );
}
#[test]
fn captured_liquidation_route_distinguishes_market_from_public_for_available_and_rejected_contexts()
{
    use crate::liquidation::LiquidationCompanionDisposition::{Available, Rejected};
    let mut distinctions = [false; 2];
    for (index, rejected) in [false, true].into_iter().enumerate() {
        let mut raw: serde_json::Value = serde_json::from_str(include_str!(
            "../../../fixtures/binance/joint-credentials/liquidation.json"
        ))
        .unwrap();
        if rejected {
            raw["o"]["X"] = serde_json::json!("INVALID_STATUS");
        }
        let market = parsed(&raw, FuturesStreamRoute::Market);
        let public = parsed(&raw, FuturesStreamRoute::Public);
        assert_eq!(
            market.event, public.event,
            "canonical values/clocks are route-independent"
        );
        assert!(
            matches!(
                (market.liquidation, public.liquidation),
                (Some(Rejected(_)), Some(Rejected(_)))
            ) == rejected
        );
        assert!(
            matches!(
                (market.liquidation, public.liquidation),
                (Some(Available(_)), Some(Available(_)))
            ) != rejected
        );
        distinctions[index] = market.liquidation != public.liquidation;
    }
    assert_eq!(
        distinctions,
        [true, true],
        "captured liquidation route was lost on Available or Rejected projection"
    );
}
