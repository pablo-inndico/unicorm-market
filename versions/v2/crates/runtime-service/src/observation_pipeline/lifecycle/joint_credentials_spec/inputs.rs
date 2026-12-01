//! Finite provider-shaped inputs, prepared outside the runtime hot path.
use v2_market_data_binance::{
    AdapterConfig, ParsedFuturesEvent, SourceProvenanceAuthority, parse_event_with_companion,
};
use v2_runtime_core::{
    DepthDelta, DepthSnapshot, ExactBookLevel, InstrumentGrid, MarketEvent, OpenInterestSample,
    SharedSettingsSnapshot, SourceIdentity, SourceVenue, TradeEvent,
};

pub(super) fn grid() -> InstrumentGrid {
    InstrumentGrid::from_increments("0.10", "0.001").unwrap()
}
pub(super) fn level(ticks: i64, quantity: &str) -> ExactBookLevel {
    grid()
        .parse_exact_level(&format!("{}.{:01}", ticks / 10, ticks % 10), quantity)
        .unwrap()
}
pub(super) fn levels(shift: i64) -> (Vec<ExactBookLevel>, Vec<ExactBookLevel>) {
    (
        (0..1000)
            .map(|n| level(200_000 + shift - n, "1.000"))
            .collect(),
        (0..1000)
            .map(|n| level(200_001 + shift + n, "1.000"))
            .collect(),
    )
}
pub(super) fn snapshot(now: u64) -> MarketEvent {
    let (bids, asks) = levels(0);
    MarketEvent::DepthSnapshot(DepthSnapshot {
        symbol: "BTCUSDT".into(),
        last_update_id: 100,
        source_generation: 1,
        grid: grid(),
        bids,
        asks,
        exchange_time_us: now - 2,
        received_time_us: now,
    })
}
pub(super) fn delta(now: u64, sequence: u64) -> MarketEvent {
    MarketEvent::Depth(DepthDelta {
        symbol: "BTCUSDT".into(),
        first_update_id: if sequence == 101 { 100 } else { sequence },
        final_update_id: sequence,
        previous_final_update_id: Some(sequence - 1),
        source_generation: 1,
        grid: grid(),
        bids: vec![level(200_000, &format!("{}.000", sequence - 99))],
        asks: vec![],
        exchange_time_us: now - 2,
        received_time_us: now,
    })
}
pub(super) fn bootstrap_trade(now: u64) -> MarketEvent {
    MarketEvent::Trade(TradeEvent {
        symbol: "BTCUSDT".into(),
        trade_id: 1,
        price: 20_000.0,
        quantity: 1.0,
        exchange_time_us: now - 2,
        received_time_us: now,
    })
}
fn parsed(
    settings: &SharedSettingsSnapshot,
    now: u64,
    data: serde_json::Value,
) -> ParsedFuturesEvent {
    let provenance = SourceProvenanceAuthority::new(settings.revision(), settings.fingerprint());
    parse_event_with_companion(
        &data.to_string(),
        now,
        &AdapterConfig::btcusdt(),
        1,
        grid(),
        &provenance,
    )
    .unwrap()
    .unwrap()
}
const FIXTURES: [&str; 3] = [
    include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../fixtures/binance/joint-credentials/trade.json"
    )),
    include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../fixtures/binance/joint-credentials/reference.json"
    )),
    include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../fixtures/binance/joint-credentials/liquidation.json"
    )),
];
fn provider_input(kind: usize, now: u64) -> serde_json::Value {
    let mut data: serde_json::Value = serde_json::from_str(FIXTURES[kind]).unwrap();
    data["E"] = ((now - 2000) / 1000).into();
    if kind == 1 {
        data["T"] = ((now + 28_800_000_000) / 1000).into();
    }
    if kind == 2 {
        data["o"]["T"] = ((now - 3000) / 1000).into();
    }
    data
}
pub(super) fn trade(settings: &SharedSettingsSnapshot, now: u64, phase: u64) -> ParsedFuturesEvent {
    let mut data = provider_input(0, now);
    data["a"] = phase.into();
    parsed(settings, now, data)
}
pub(super) fn reference(settings: &SharedSettingsSnapshot, now: u64) -> ParsedFuturesEvent {
    parsed(settings, now, provider_input(1, now))
}
pub(super) fn liquidation(settings: &SharedSettingsSnapshot, now: u64) -> ParsedFuturesEvent {
    parsed(settings, now, provider_input(2, now))
}
pub(super) fn open_interest(
    settings: &SharedSettingsSnapshot,
    now: u64,
    phase: u64,
) -> MarketEvent {
    MarketEvent::OpenInterest(OpenInterestSample {
        source: SourceIdentity {
            venue: SourceVenue::FuturesPerpetual,
            instrument: "BTCUSDT".into(),
            sequence: phase,
            event_time_us: now - 2,
            receive_time_us: now,
            source_revision: settings.revision(),
            source_fingerprint: settings.fingerprint(),
        },
        open_interest_base: 100.0 + phase as f64,
        requested_cadence_us: settings.candidate().open_interest_poll_us,
        observed_cadence_us: None,
        rate_limited: false,
    })
}
