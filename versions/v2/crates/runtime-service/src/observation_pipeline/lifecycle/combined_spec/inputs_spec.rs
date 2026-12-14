//! Normalized direct-adapter inputs, not publication or capability fabrication.
use v2_market_observation::*;
use v2_runtime_core::SharedSettingsSnapshot;
pub(super) const FAMILIES: [ObservationFamily; 4] = [
    ObservationFamily::ExecutedTrade,
    ObservationFamily::ReferencePrice,
    ObservationFamily::CurrentOpenInterest,
    ObservationFamily::ForcedLiquidation,
];
pub(super) fn input(
    settings: &SharedSettingsSnapshot,
    family: ObservationFamily,
    sequence: u64,
) -> TypedObservation {
    let (route, payload) = match family {
        ObservationFamily::ExecutedTrade => (
            SourceRoute::FuturesPublicTrade,
            ObservationPayload::ExecutedTrade {
                side: TradeSide::Buy,
                price: 100.0,
                total_quantity: 4.0,
            },
        ),
        ObservationFamily::ReferencePrice => (
            SourceRoute::MarkPrice,
            ObservationPayload::ReferencePrice {
                mark_price: 101.0,
                index_price: Some(100.0),
                estimated_settle_price: None,
                funding_rate: None,
                next_funding_time_us: None,
            },
        ),
        ObservationFamily::CurrentOpenInterest => (
            SourceRoute::CurrentOpenInterest,
            ObservationPayload::CurrentOpenInterest {
                open_interest_base: 12.0,
                requested_cadence_us: settings.candidate().open_interest_poll_us,
                observed_cadence_us: None,
                rate_limited: false,
            },
        ),
        ObservationFamily::ForcedLiquidation => (
            SourceRoute::ForcedLiquidation,
            ObservationPayload::ForcedLiquidation {
                side: TradeSide::Sell,
                price: 100.0,
                original_quantity: 4.0,
                filled_quantity: 4.0,
                partial_coverage: true,
            },
        ),
        _ => panic!("undeclared fixture input"),
    };
    let source = SourceIdentity::new(
        VenueId::Binance,
        MarketFamily::UsdM,
        PairIdentity::new(settings.pair().as_str()).unwrap(),
        route,
        IdentityProvenance::CompatibilityRoute,
        7,
        settings.revision(),
        settings.fingerprint(),
    );
    let now = crate::now_us();
    Observation::new(
        ObservationHeader::new(
            payload.data_class(),
            family,
            ProviderSampleIdentity::new(source, sequence, now, now).unwrap(),
            [],
        ),
        payload,
    )
}

/// Raw provider units are converted only when constructing external test input.
pub(super) fn trade(
    settings: &SharedSettingsSnapshot,
    sequence: u64,
) -> v2_market_data_binance::ParsedFuturesEvent {
    let at = crate::now_us();
    let raw = include_str!("../../../../../../fixtures/binance/joint-source-trade.json.template")
        .replace("BTCUSDT", settings.pair().as_str())
        .replace(
            "@EVENT_MS@",
            &v2_runtime_core::micros_to_millis_floor(at).to_string(),
        )
        .replace("@SEQUENCE@", &sequence.to_string());
    let mut c = v2_market_data_binance::AdapterConfig::btcusdt_market();
    c.symbol = settings.pair().as_str().to_owned();
    c.pair = c.symbol.clone();
    c.source_revision = settings.revision();
    c.source_fingerprint = settings.fingerprint();
    v2_market_data_binance::parse_event_with_companion(
        &raw,
        at,
        &c,
        7,
        v2_runtime_core::InstrumentGrid::decimal_atoms(),
        &v2_market_data_binance::SourceProvenanceAuthority::new(
            settings.revision(),
            settings.fingerprint(),
        ),
    )
    .unwrap()
    .unwrap()
}
