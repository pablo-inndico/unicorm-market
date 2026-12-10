//! Instrument the actual decode call without adding production state or APIs.
use super::*;
use std::cell::Cell;
thread_local! { static DECODES: Cell<u64> = const { Cell::new(0) }; }
pub(super) fn note_decode() {
    DECODES.with(|v| v.set(v.get() + 1));
}
fn count() -> u64 {
    DECODES.with(Cell::get)
}

#[test]
fn one_decode_projects_canonical_companion_and_reused_normalized_fields() {
    DECODES.with(|v| v.set(0));
    let config = AdapterConfig::btcusdt_market();
    let raw = include_str!("../../../../fixtures/binance/joint-source-trade.json.template")
        .replace("@EVENT_MS@", "2")
        .replace("@SEQUENCE@", "1");
    let parsed = parse_event_with_companion(
        &raw,
        3_000,
        &config,
        7,
        InstrumentGrid::decimal_atoms(),
        &SourceProvenanceAuthority::new(config.source_revision, config.source_fingerprint),
    )
    .unwrap()
    .unwrap();
    let AggregateTradeCompanionDisposition::Available(value) = parsed.companion else {
        panic!("actual rich trade")
    };
    let MarketEvent::AggressorTrade(event) = &parsed.event else {
        panic!("canonical trade")
    };
    assert_eq!(event.price.to_bits(), value.price.to_bits());
    assert_eq!(event.quantity.to_bits(), value.total_quantity.to_bits());
    for _ in 0..32 {
        let held = parsed.clone();
        assert_eq!(held.companion, parsed.companion);
    }
    assert_eq!(
        count(),
        1,
        "normalized consumers must not decode provider bytes again"
    );
}

#[test]
fn malformed_provider_text_records_one_decode_attempt_and_no_projected_fact() {
    DECODES.with(|v| v.set(0));
    let config = AdapterConfig::btcusdt_market();
    assert!(
        parse_event_with_companion(
            "{",
            3_000,
            &config,
            7,
            InstrumentGrid::decimal_atoms(),
            &SourceProvenanceAuthority::new(config.source_revision, config.source_fingerprint)
        )
        .is_err()
    );
    assert_eq!(count(), 1);
}
