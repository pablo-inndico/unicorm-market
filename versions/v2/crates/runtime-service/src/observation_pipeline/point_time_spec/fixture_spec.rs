//! Provider fixtures use the actual existing parser and canonical dispatch.
use crate::observation_pipeline::mark_transport_spec::fixture::Fixture;
use v2_market_data_binance::{AdapterConfig, ParsedFuturesEvent, SourceProvenanceAuthority};
use v2_runtime_core::{InstrumentGrid, SharedSettingsSnapshot};

pub(super) fn received_time() -> u64 {
    v2_runtime_core::millis_to_micros(v2_runtime_core::micros_to_millis_floor(crate::now_us()))
        .unwrap()
}
fn time_field(key: &str, native: Option<u64>) -> String {
    native.map_or_else(String::new, |time| {
        format!(
            ",\"{key}\":{}",
            v2_runtime_core::micros_to_millis_floor(time)
        )
    })
}
fn mark_payload(native: Option<u64>, rich: bool, price: u64) -> String {
    include_str!("../../../../../fixtures/binance/point-time-mark.json.template")
        .replace("@PRICE@", &price.to_string())
        .replace("@INDEX_FIELD@", if rich { ",\"i\":\"100\"" } else { "" })
        .replace("@TIME_FIELD@", &time_field("E", native))
}
pub(super) fn mark(
    settings: &SharedSettingsSnapshot,
    native: bool,
    generation: u64,
    received: u64,
) -> ParsedFuturesEvent {
    let raw = mark_payload(native.then_some(received), true, 101);
    let mut config = AdapterConfig::btcusdt_market();
    config.source_revision = settings.revision();
    config.source_fingerprint = settings.fingerprint();
    v2_market_data_binance::parse_event_with_companion(
        &raw,
        received,
        &config,
        generation,
        InstrumentGrid::decimal_atoms(),
        &SourceProvenanceAuthority::new(settings.revision(), settings.fingerprint()),
    )
    .unwrap()
    .unwrap()
}
pub(super) fn published(
    native: bool,
) -> std::sync::Arc<v2_market_observation::ObservationSnapshot> {
    let fixture = Fixture::new();
    let received = received_time();
    let envelope = mark(&fixture.settings, native, 7, received);
    let expected = envelope.mark.unwrap().frame;
    let revision = fixture.revision();
    fixture.send(envelope);
    assert_eq!(
        fixture.revision(),
        revision + 1,
        "real canonical acceptance"
    );
    let snapshot = fixture.wait_mark(received);
    let reference = snapshot.reference.unwrap();
    let fact = reference.mark.unwrap().fact;
    assert_eq!(
        fact.identity.event_time_us, received,
        "normalized clocks deliberately coincide in both cases"
    );
    assert_eq!(fact.identity.receive_time_us, received);
    assert_eq!(fact.identity.provider_sequence, expected.provider_sequence);
    assert_eq!(fact.identity.source.source_generation, 7);
    assert_eq!(fact.price.to_bits(), expected.mark_price_bits);
    assert!(
        reference.mark_index_premium.metric.value.is_some(),
        "healthy descriptive baseline"
    );
    assert_eq!(
        reference.mark_index_premium.metric.availability,
        v2_market_observation::ObservationAvailability::Authoritative
    );
    let quality = snapshot.point_currency.as_ref().unwrap();
    assert_eq!(
        quality.mark.state,
        v2_market_observation::PointCurrencyState::Current
    );
    assert_eq!(
        quality.index.state,
        v2_market_observation::PointCurrencyState::Current
    );
    snapshot
}

use crate::market_worker_open_interest::slot::{self, CurrentOiSource};
use crate::observation_pipeline::{ingress::ObservationIngress, mapper::ObservationWorkItem};
use v2_market_data_binance::source_time::ParsedOpenInterest;
pub(in crate::observation_pipeline) fn time_base() -> u64 {
    received_time() - 5_000
}
pub(in crate::observation_pipeline) fn source(
    settings: &SharedSettingsSnapshot,
    generation: u64,
) -> CurrentOiSource<()> {
    slot::start_source(settings.clone(), || Ok(()), || Some(generation))
        .unwrap()
        .unwrap()
}
pub(in crate::observation_pipeline) fn oi(
    settings: &SharedSettingsSnapshot,
    native: bool,
    sequence: u64,
    quantity: f64,
    received: u64,
) -> ParsedOpenInterest {
    let raw = include_str!("../../../../../fixtures/binance/point-time-oi.json.template")
        .replace("@QUANTITY@", &quantity.to_string())
        .replace(
            "@TIME_FIELD@",
            &time_field("time", native.then_some(received)),
        );
    v2_market_data_binance::source_time::parse_open_interest_with_time(
        &raw,
        received,
        sequence,
        settings.candidate().open_interest_poll_us,
        Some(1_000),
        settings.revision(),
        settings.fingerprint(),
        false,
    )
    .unwrap()
}
pub(in crate::observation_pipeline) fn send_oi(
    f: &Fixture,
    source: &CurrentOiSource<()>,
    parsed: ParsedOpenInterest,
) {
    let captured = source.capture_with_time(parsed).unwrap();
    crate::workers_market::accept_polled_open_interest_event(
        &f.state,
        &f.projection,
        &f.evidence,
        Some(captured),
        &f.pipeline,
    );
}
pub(in crate::observation_pipeline) fn wait_oi(
    f: &Fixture,
    sequence: u64,
) -> std::sync::Arc<v2_market_observation::ObservationSnapshot> {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
    loop {
        if let Some(snapshot) = f.pipeline.snapshot()
            && snapshot
                .open_interest
                .as_ref()
                .and_then(|v| v.current)
                .is_some_and(|v| v.identity.provider_sequence == sequence)
        {
            return snapshot;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "actual OI owner publication"
        );
        std::thread::yield_now();
    }
}
pub(in crate::observation_pipeline) fn mark_at(
    settings: &SharedSettingsSnapshot,
    native: Option<u64>,
    generation: u64,
    rich: bool,
    price: u64,
    received: u64,
) -> ParsedFuturesEvent {
    let raw = mark_payload(native, rich, price);
    let mut config = AdapterConfig::btcusdt_market();
    config.source_revision = settings.revision();
    config.source_fingerprint = settings.fingerprint();
    v2_market_data_binance::parse_event_with_companion(
        &raw,
        received,
        &config,
        generation,
        InstrumentGrid::decimal_atoms(),
        &SourceProvenanceAuthority::new(settings.revision(), settings.fingerprint()),
    )
    .unwrap()
    .unwrap()
}
pub(super) fn mark_work(
    ingress: &ObservationIngress,
    settings: &SharedSettingsSnapshot,
    native: Option<u64>,
    rich: bool,
    price: u64,
    received: u64,
) -> ObservationWorkItem {
    let parsed = mark_at(settings, native, 1, rich, price, received);
    crate::observation_pipeline::point_transport::mark_item_with_time(
        ingress,
        &parsed.event,
        parsed.mark.unwrap(),
        parsed.source_time,
        settings,
    )
    .unwrap()
}
pub(super) fn oi_work(
    ingress: &ObservationIngress,
    settings: &SharedSettingsSnapshot,
    native: bool,
    sequence: u64,
    quantity: f64,
    received: u64,
) -> ObservationWorkItem {
    let source = source(settings, 5);
    let (event, time) = oi(settings, native, sequence, quantity, received).into_parts();
    crate::observation_pipeline::point_transport::oi_item_with_time(
        ingress,
        &event,
        source.binding(),
        Some(time),
        settings,
    )
    .unwrap()
}
