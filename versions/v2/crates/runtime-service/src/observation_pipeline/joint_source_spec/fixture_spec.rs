//! Provider fixtures exercise the existing parser, canonical dispatch and owners.
use crate::observation_pipeline::{
    ingress::ObservationIngressSnapshot, mark_transport_spec::fixture::Fixture,
    point_time_spec::fixture as points,
};
use std::{
    sync::Arc,
    time::{Duration, Instant},
};
use v2_market_data_binance::{AdapterConfig, ParsedFuturesEvent, SourceProvenanceAuthority};
use v2_market_observation::{ObservationFamily, ObservationSnapshot};
use v2_runtime_core::{InstrumentGrid, SettingsCandidate, SettingsPort, SharedSettingsSnapshot};

pub(super) fn runtime() -> Fixture {
    runtime_with_trade(true)
}
pub(super) fn runtime_with_trade(enabled: bool) -> Fixture {
    runtime_with_roles(enabled, true, true)
}
pub(super) fn runtime_with_roles(trade: bool, reference: bool, liquidation: bool) -> Fixture {
    let mut candidate = SettingsCandidate::minimal("BTCUSDT");
    candidate.dataset_policy.enabled = false;
    candidate.observation_policy.companion_recording_enabled = false;
    candidate.observation_policy.executed_trade_bridge = trade;
    candidate.observation_policy.reference_price_bridge = reference;
    candidate.observation_policy.current_open_interest_bridge = true;
    candidate.observation_policy.forced_liquidation_bridge = liquidation;
    let port = SettingsPort::new();
    let settings = port.apply(candidate).unwrap();
    Fixture::from_settings(port, settings)
}
pub(super) fn time() -> u64 {
    points::time_base() - 20_000
}
pub(super) fn mark(f: &Fixture, epoch: u64, time: u64) -> Arc<ObservationSnapshot> {
    f.send(points::mark_at(
        &f.settings,
        Some(time),
        epoch,
        true,
        101,
        time,
    ));
    f.wait_mark(time)
}
pub(super) fn oi(f: &Fixture, time: u64) -> Arc<ObservationSnapshot> {
    let source = points::source(&f.settings, 3);
    for (sequence, quantity) in [(1, 10.0), (2, 12.0)] {
        points::send_oi(
            f,
            &source,
            points::oi(
                &f.settings,
                true,
                sequence,
                quantity,
                time + sequence * 1_000,
            ),
        );
        points::wait_oi(f, sequence);
    }
    points::wait_oi(f, 2)
}
pub(super) fn trade(
    settings: &SharedSettingsSnapshot,
    epoch: u64,
    sequence: u64,
    time: u64,
) -> ParsedFuturesEvent {
    let raw = include_str!("../../../../../fixtures/binance/joint-source-trade.json.template")
        .replace(
            "@EVENT_MS@",
            &v2_runtime_core::micros_to_millis_floor(time).to_string(),
        )
        .replace("@SEQUENCE@", &sequence.to_string());
    let mut config = AdapterConfig::btcusdt_market();
    config.source_revision = settings.revision();
    config.source_fingerprint = settings.fingerprint();
    v2_market_data_binance::parse_event_with_companion(
        &raw,
        time,
        &config,
        epoch,
        InstrumentGrid::decimal_atoms(),
        &SourceProvenanceAuthority::new(settings.revision(), settings.fingerprint()),
    )
    .unwrap()
    .unwrap()
}
pub(super) fn liquidation(
    settings: &SharedSettingsSnapshot,
    epoch: u64,
    time: u64,
) -> ParsedFuturesEvent {
    let ms = v2_runtime_core::micros_to_millis_floor(time);
    let raw = include_str!("../../../../../fixtures/binance/joint-credentials/liquidation.json")
        .replace("\"E\": 2,", &format!("\"E\": {ms},"))
        .replace("\"T\": 1", &format!("\"T\": {}", ms - 1));
    let mut config = AdapterConfig::btcusdt_market();
    config.source_revision = settings.revision();
    config.source_fingerprint = settings.fingerprint();
    v2_market_data_binance::parse_event_with_companion(
        &raw,
        time,
        &config,
        epoch,
        InstrumentGrid::decimal_atoms(),
        &SourceProvenanceAuthority::new(settings.revision(), settings.fingerprint()),
    )
    .unwrap()
    .unwrap()
}
pub(super) fn wait(
    f: &Fixture,
    predicate: impl Fn(&ObservationSnapshot) -> bool,
) -> Arc<ObservationSnapshot> {
    let deadline = Instant::now() + Duration::from_secs(2);
    loop {
        if let Some(snapshot) = f.pipeline.snapshot()
            && predicate(&snapshot)
        {
            return snapshot;
        }
        assert!(
            Instant::now() < deadline,
            "joint source owner did not publish the expected input"
        );
        std::thread::yield_now();
    }
}
pub(super) fn wait_trade(f: &Fixture, epoch: u64, sequence: u64) -> Arc<ObservationSnapshot> {
    wait(f, |s| {
        s.families.iter().any(|r| {
            r.family == ObservationFamily::ExecutedTrade
                && r.generation == epoch
                && r.last_sequence == sequence
        })
    })
}
pub(super) fn ingress(f: &Fixture) -> ObservationIngressSnapshot {
    let plan = f.pipeline.active.read().unwrap();
    plan.as_ref()
        .unwrap()
        .active
        .as_ref()
        .unwrap()
        .ingress
        .snapshot()
}
pub(super) fn loss(
    f: &Fixture,
    loss: crate::observation_pipeline::ingress::ObservationIngressLoss,
) {
    let plan = f.pipeline.active.read().unwrap();
    plan.as_ref()
        .unwrap()
        .active
        .as_ref()
        .unwrap()
        .ingress
        .record_loss(loss);
}
