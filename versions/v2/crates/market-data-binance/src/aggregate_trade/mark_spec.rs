use super::*;
use crate::{
    AdapterConfig, AggregateTradeCompanionDisposition, SourceProvenanceAuthority,
    parse_event_with_companion,
};
use v2_runtime_core::{InstrumentGrid, MarketEvent};

fn parse(
    index: bool,
    generation: u64,
    provenance: &SourceProvenanceAuthority,
) -> crate::ParsedFuturesEvent {
    let raw = if index {
        r#"{"e":"markPriceUpdate","s":"BTCUSDT","E":1000,"p":"100","i":"99","P":"98","r":"-0.0","T":2000}"#
    } else {
        r#"{"e":"markPriceUpdate","s":"BTCUSDT","E":1000,"p":"100"}"#
    };
    parse_event_with_companion(
        raw,
        1_000_001,
        &AdapterConfig::btcusdt_market(),
        generation,
        InstrumentGrid::decimal_atoms(),
        provenance,
    )
    .unwrap()
    .unwrap()
}

#[test]
fn actual_parser_captures_attempt_generation_for_both_mark_representations() {
    let provenance = SourceProvenanceAuthority::new(11, 22);
    for rich in [false, true] {
        let parsed = parse(rich, 7, &provenance);
        let context = parsed
            .mark
            .expect("the parser discarded the frame's attempt generation");
        assert_eq!(context.source_generation, 7);
        assert_eq!(
            (context.source_revision, context.source_fingerprint),
            (11, 22)
        );
        assert_eq!(context.market_family, FuturesMarketFamily::UsdM);
        assert_eq!(context.route, FuturesStreamRoute::Market);
        assert_eq!(context.symbol.as_str(), "BTCUSDT");
        assert_eq!(context.pair.as_str(), "BTCUSDT");
        assert_eq!(context.frame.event_time_us, 1_000_000);
        assert_eq!(context.frame.receive_time_us, 1_000_001);
        assert_eq!(
            context.frame.provider_sequence,
            if rich { 1000 } else { 1_000_000 }
        );
    }
}

#[test]
fn queued_mark_context_does_not_follow_later_attempt_or_settings_updates() {
    let provenance = SourceProvenanceAuthority::new(11, 22);
    let first = parse(true, 7, &provenance);
    let captured = first.mark.expect("queued frame needs captured context");
    provenance.update(33, 44);
    let replacement = parse(true, 8, &provenance);
    assert_eq!(first.mark, Some(captured));
    assert_eq!(
        (
            captured.source_generation,
            captured.source_revision,
            captured.source_fingerprint
        ),
        (7, 11, 22)
    );
    let next = replacement.mark.unwrap();
    assert_eq!(
        (
            next.source_generation,
            next.source_revision,
            next.source_fingerprint
        ),
        (8, 33, 44)
    );
}

#[test]
fn real_parser_binds_every_rich_payload_field_without_sequence_conversion() {
    let parsed = parse(true, 9, &SourceProvenanceAuthority::new(11, 22));
    let context = parsed.mark.expect("rich mark context missing");
    let MarketEvent::ReferencePrice(event) = parsed.event else {
        panic!("rich representation");
    };
    assert_eq!(context.frame.kind, MarkPriceFrameKind::Reference);
    assert_eq!(context.frame.provider_sequence, event.source.sequence);
    assert_eq!(context.frame.mark_price_bits, event.mark_price.to_bits());
    assert_eq!(
        context.frame.index_price_bits,
        event.index_price.map(f64::to_bits)
    );
    assert_eq!(
        context.frame.estimated_settle_price_bits,
        event.estimated_settle_price.map(f64::to_bits)
    );
    assert_eq!(context.frame.funding_rate_bits, Some((-0.0f64).to_bits()));
    assert_eq!(
        context.frame.next_funding_time_us,
        event.next_funding_time_us
    );
}

#[test]
fn non_mark_frame_keeps_its_existing_trade_companion_and_no_mark_context() {
    let raw =
        r#"{"e":"aggTrade","s":"BTCUSDT","E":1000,"T":1000,"a":1,"p":"100","q":"2","m":false}"#;
    let parsed = parse_event_with_companion(
        raw,
        1_000_001,
        &AdapterConfig::btcusdt_market(),
        7,
        InstrumentGrid::decimal_atoms(),
        &SourceProvenanceAuthority::new(11, 22),
    )
    .unwrap()
    .unwrap();
    assert!(parsed.mark.is_none());
    let AggregateTradeCompanionDisposition::Available(trade) = parsed.companion else {
        panic!("trade companion");
    };
    assert_eq!((trade.source_generation, trade.aggregate_id), (7, 1));
    assert!(parsed.liquidation.is_none());
}

#[test]
fn context_is_fixed_size_and_preserves_optional_float_words() {
    assert!(std::mem::size_of::<MarkPriceCompanion>() <= 256);
    assert!(std::mem::size_of::<crate::ParsedFuturesEvent>() <= 1024);
    let frame = MarkPriceFrame {
        kind: MarkPriceFrameKind::Reference,
        provider_sequence: 1,
        event_time_us: 1,
        receive_time_us: 2,
        mark_price_bits: 100.0f64.to_bits(),
        index_price_bits: None,
        estimated_settle_price_bits: None,
        funding_rate_bits: Some(0.0f64.to_bits()),
        next_funding_time_us: None,
    };
    let mut changed = frame;
    changed.funding_rate_bits = Some((-0.0f64).to_bits());
    assert_ne!(
        frame, changed,
        "equal numeric zeros are different frame words"
    );
    changed.funding_rate_bits = None;
    assert_ne!(frame, changed, "absence is not a reported zero");
    eprintln!(
        "mark_context_bytes={} futures_envelope_bytes={}",
        std::mem::size_of::<MarkPriceCompanion>(),
        std::mem::size_of::<crate::ParsedFuturesEvent>()
    );
}
