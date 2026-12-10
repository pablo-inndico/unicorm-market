use super::*;
use crate::{AdapterConfig, SourceProvenanceAuthority, parse_event_with_companion};
use v2_runtime_core::{InstrumentGrid, MarketEvent};
fn mark(time: Option<serde_json::Value>, rich: bool) -> crate::ParsedFuturesEvent {
    let mut raw = serde_json::json!({"e":"markPriceUpdate","s":"BTCUSDT","p":"101"});
    if rich {
        raw["i"] = serde_json::json!("100");
    }
    if let Some(time) = time {
        raw["E"] = time;
    }
    let mut config = AdapterConfig::btcusdt_market();
    config.source_revision = 3;
    config.source_fingerprint = 5;
    parse_event_with_companion(
        &raw.to_string(),
        1_000_000,
        &config,
        7,
        InstrumentGrid::decimal_atoms(),
        &SourceProvenanceAuthority::new(3, 5),
    )
    .unwrap()
    .unwrap()
}
#[test]
fn mark_basis_uses_parsed_option_not_clock_equality_or_key_presence() {
    for rich in [false, true] {
        for (field, expected) in [
            (Some(serde_json::json!(1000)), SourceTimeBasis::Provider),
            (None, SourceTimeBasis::ReceiveFallback),
            (
                Some(serde_json::Value::Null),
                SourceTimeBasis::ReceiveFallback,
            ),
            (
                Some(serde_json::json!("invalid")),
                SourceTimeBasis::ReceiveFallback,
            ),
        ] {
            let parsed = mark(field, rich);
            let context = parsed.mark.unwrap();
            assert_eq!(context.frame.event_time_us, context.frame.receive_time_us);
            assert_eq!(
                parsed.source_time.unwrap().basis_for_mark(context),
                Some(expected)
            );
        }
        let parsed = mark(Some(serde_json::json!(0)), rich);
        let context = parsed.mark.unwrap();
        assert_eq!(context.frame.event_time_us, 0);
        assert_eq!(
            parsed.source_time.unwrap().basis_for_mark(context),
            Some(SourceTimeBasis::Provider)
        );
    }
}
#[test]
fn mark_proof_binds_original_frame_epoch_pair_role_and_words_but_allows_settings_rebase() {
    let parsed = mark(Some(serde_json::json!(1000)), true);
    let original = parsed.mark.unwrap();
    let proof = parsed.source_time.unwrap();
    for part in 0..5 {
        let mut changed = original;
        match part {
            0 => changed.source_generation += 1,
            1 => changed.pair = crate::AdapterPairIdentity::new("ETHUSDT").unwrap(),
            2 => changed.frame.mark_price_bits ^= 1,
            3 => changed.frame.receive_time_us += 1,
            _ => changed.route = crate::FuturesStreamRoute::Public,
        }
        assert_eq!(proof.basis_for_mark(changed), None, "part {part}");
    }
    let mut rebased = original;
    rebased.source_revision += 1;
    rebased.source_fingerprint += 1;
    assert_eq!(
        proof.basis_for_mark(rebased),
        Some(SourceTimeBasis::Provider)
    );
    assert_eq!(
        SourceTimeEvidence::unknown().basis_for_mark(rebased),
        Some(SourceTimeBasis::Unknown)
    );
}
fn oi(raw: &str) -> ParsedOpenInterest {
    parse_open_interest_with_time(raw, 1_000_000, 17, 1_000_000, Some(1), 3, 5, false).unwrap()
}
#[test]
fn oi_original_basis_survives_identical_normalization_and_legacy_api() {
    let native = r#"{"symbol":"BTCUSDT","openInterest":"12.5","time":1000}"#;
    let fallback = r#"{"symbol":"BTCUSDT","openInterest":"12.5"}"#;
    let a = oi(native);
    let b = oi(fallback);
    assert_eq!(a.event(), b.event());
    for (parsed, expected, raw) in [
        (a, SourceTimeBasis::Provider, native),
        (b, SourceTimeBasis::ReceiveFallback, fallback),
    ] {
        let (event, proof) = parsed.into_parts();
        assert_eq!(proof.basis_for_open_interest(&event), Some(expected));
        assert_eq!(
            event,
            crate::parse_open_interest(raw, 1_000_000, 17, 1_000_000, Some(1), 3, 5, false)
                .unwrap()
        );
    }
}
#[test]
fn oi_frame_rejects_value_cadence_clock_or_pair_reuse_without_inventing_settings_dependency() {
    let (event, proof) =
        oi(r#"{"symbol":"BTCUSDT","openInterest":"12.5","time":1000}"#).into_parts();
    for part in 0..6 {
        let mut changed = event.clone();
        let MarketEvent::OpenInterest(value) = &mut changed else {
            panic!("OI")
        };
        match part {
            0 => value.open_interest_base += 1.0,
            1 => value.requested_cadence_us += 1,
            2 => value.source.receive_time_us += 1,
            3 => value.source.instrument = "ETHUSDT".into(),
            4 => value.source.sequence += 1,
            _ => value.rate_limited = true,
        }
        assert_eq!(proof.basis_for_open_interest(&changed), None, "part {part}");
    }
    let mut changed = event;
    let MarketEvent::OpenInterest(value) = &mut changed else {
        panic!("OI")
    };
    value.source.source_revision += 1;
    value.source.source_fingerprint += 1;
    assert_eq!(
        proof.basis_for_open_interest(&changed),
        Some(SourceTimeBasis::Provider)
    );
}
#[test]
fn time_evidence_is_fixed_and_does_not_claim_clock_accuracy() {
    assert!(std::mem::size_of::<SourceTimeEvidence>() <= 256);
    eprintln!(
        "source_time_evidence_bytes={} futures_envelope_bytes={} oi_envelope_bytes={}",
        std::mem::size_of::<SourceTimeEvidence>(),
        std::mem::size_of::<crate::ParsedFuturesEvent>(),
        std::mem::size_of::<ParsedOpenInterest>()
    );
}
