//! Real canonical/observation dispatch; provider examples stay at this test boundary.
use v2_market_data_binance::{AdapterConfig, ParsedFuturesEvent, SourceProvenanceAuthority};
use v2_runtime_core::{InstrumentGrid, MarketEvent, SharedSettingsSnapshot};
pub(crate) mod fixture;
use fixture::{Fixture, attach_context};

fn parsed(
    s: &SharedSettingsSnapshot,
    rich: bool,
    generation: u64,
    price: u64,
) -> ParsedFuturesEvent {
    // Only this provider fixture boundary renders milliseconds; runtime values stay canonical.
    let event_ms = v2_runtime_core::micros_to_millis_floor(crate::now_us());
    let index = if rich { ",\"i\":\"100\"" } else { "" };
    let raw = include_str!("../../../../fixtures/binance/oi-mark-retirement.json.template")
        .trim_end_matches('\n')
        .replace("@EVENT_MS@", &event_ms.to_string())
        .replace("@MARK_PRICE@", &price.to_string())
        .replace("@INDEX_FIELD@", index);
    let mut config = AdapterConfig::btcusdt_market();
    config.source_revision = s.revision();
    config.source_fingerprint = s.fingerprint();
    v2_market_data_binance::parse_event_with_companion(
        &raw,
        crate::now_us(),
        &config,
        generation,
        InstrumentGrid::decimal_atoms(),
        &SourceProvenanceAuthority::new(s.revision(), s.fingerprint()),
    )
    .unwrap()
    .unwrap()
}
fn with_context(
    s: &SharedSettingsSnapshot,
    rich: bool,
    generation: u64,
    price: u64,
) -> ParsedFuturesEvent {
    let mut e = parsed(s, rich, generation, price);
    attach_context(&mut e, s, generation);
    e
}

#[test]
fn actual_canonical_acceptance_publishes_captured_mark_generation() {
    for rich in [false, true] {
        let f = Fixture::new();
        let e = with_context(&f.settings, rich, 7, 100);
        let c = e.mark.unwrap();
        let before = f.revision();
        f.send(e);
        assert_eq!(f.revision(), before + 1);
        let s = f.wait_mark(c.frame.receive_time_us);
        let mark = s.reference.unwrap().mark.unwrap().fact;
        assert_eq!(
            mark.identity.source.source_generation, 7,
            "dispatcher substituted compatibility generation"
        );
        assert_eq!(mark.identity.provider_sequence, c.frame.provider_sequence);
        assert_eq!(mark.price.to_bits(), c.frame.mark_price_bits);
        assert_eq!(
            mark.identity.source.settings_revision,
            f.settings.revision()
        );
    }
}

#[test]
fn transport_envelope_missing_context_cannot_fall_back_to_generation_one() {
    let f = Fixture::new();
    let mut e = parsed(&f.settings, true, 7, 100);
    e.mark = None;
    let before = f.revision();
    f.send(e);
    assert_eq!(f.revision(), before + 1, "canonical price remains accepted");
    assert_eq!(
        f.ingress_status().high_water,
        0,
        "missing transport metadata manufactured a compatibility observation"
    );
}

#[test]
fn invalid_present_context_never_falls_back_or_poisons_foreign_scope() {
    use v2_market_data_binance::{
        AdapterPairIdentity, FuturesMarketFamily, FuturesStreamRoute, MarkPriceFrameKind,
    };
    for field in 0..14 {
        let f = Fixture::new();
        let mut e = with_context(&f.settings, true, 7, 100);
        let c = e.mark.as_mut().unwrap();
        match field {
            0 => c.source_generation = 0,
            1 => c.pair = AdapterPairIdentity::new("ETHUSDT").unwrap(),
            2 => c.symbol = AdapterPairIdentity::new("ETHUSDT").unwrap(),
            3 => c.market_family = FuturesMarketFamily::CoinM,
            4 => c.route = FuturesStreamRoute::Public,
            5 => c.frame.kind = MarkPriceFrameKind::MarkOnly,
            6 => c.frame.provider_sequence += 1,
            7 => c.frame.event_time_us += 1,
            8 => c.frame.receive_time_us += 1,
            9 => c.frame.mark_price_bits = 900.0f64.to_bits(),
            10 => c.frame.index_price_bits = None,
            11 => c.frame.estimated_settle_price_bits = Some(1),
            12 => c.frame.funding_rate_bits = Some((-0.0f64).to_bits()),
            _ => c.frame.next_funding_time_us = Some(1),
        }
        f.send(e);
        assert_eq!(
            f.ingress_status().high_water,
            0,
            "invalid context component {field}"
        );
        if (1..=4).contains(&field) {
            assert_eq!(
                f.ingress_status().drops,
                0,
                "foreign origin must not poison this Settings scope"
            );
            assert_eq!(f.ingress_status().loss_boundaries, 0);
            assert_eq!(f.ingress_status().lineage_overflow, 0);
        }
    }
}

#[test]
fn actual_canonical_rejection_emits_no_mark_observation() {
    let f = Fixture::new();
    let mut e = with_context(&f.settings, true, 7, 100);
    if let MarketEvent::ReferencePrice(v) = &mut e.event {
        v.source.instrument = "ETHUSDT".into();
    }
    let before = f.revision();
    f.send(e);
    assert_eq!(f.revision(), before);
    assert_eq!(f.ingress_generation(), 0);
}

#[test]
fn context_free_legacy_entrypoint_keeps_explicit_compatibility_mapping() {
    let f = Fixture::new();
    let e = parsed(&f.settings, true, 7, 100);
    let time = if let MarketEvent::ReferencePrice(v) = &e.event {
        v.source.receive_time_us
    } else {
        panic!("rich")
    };
    crate::workers_market::accept_polled_event(
        &f.state,
        &f.projection,
        &f.evidence,
        Some(e.event),
        None,
        &f.pipeline,
    );
    let s = f.wait_mark(time);
    assert_eq!(
        s.reference
            .unwrap()
            .mark
            .unwrap()
            .fact
            .identity
            .source
            .source_generation,
        1
    );
}

#[test]
fn new_generation_cross_representation_reset_reaches_oi_and_old_frame_is_retired() {
    let f = Fixture::new();
    f.current();
    let first = with_context(&f.settings, false, 7, 100);
    let old = first.clone();
    let first_context = first.mark.unwrap();
    f.send(first);
    f.wait_mark(first_context.frame.receive_time_us);
    let second = with_context(&f.settings, true, 8, 110);
    let context = second.mark.unwrap();
    assert!(
        context.frame.provider_sequence < first_context.frame.provider_sequence,
        "actual parser representations differ"
    );
    f.send(second);
    let s = f.wait_mark(context.frame.receive_time_us);
    assert_eq!(
        s.reference
            .unwrap()
            .mark
            .unwrap()
            .fact
            .identity
            .source
            .source_generation,
        8
    );
    let oi = s.open_interest.unwrap();
    assert_eq!(oi.marked_quote_amount.value, Some(220.0));
    let inputs = oi.marked_inputs.unwrap();
    assert_eq!(inputs.current.source.source_generation, 1);
    assert_eq!(inputs.mark.unwrap().source.source_generation, 8);
    f.send(old);
    assert_eq!(
        f.ingress_generation(),
        8,
        "late frame cannot advance/rewind admitted mark epoch"
    );
    let final_view = f.pipeline.snapshot().unwrap();
    assert_eq!(
        final_view
            .reference
            .unwrap()
            .mark
            .unwrap()
            .fact
            .identity
            .source
            .source_generation,
        8
    );
}

#[test]
fn settings_restamping_preserves_the_captured_transport_generation() {
    use v2_runtime_core::{SettingsCandidate, SettingsPort};
    let port = SettingsPort::new();
    let mut c = SettingsCandidate::minimal("BTCUSDT");
    c.dataset_policy.enabled = false;
    c.observation_policy.companion_recording_enabled = false;
    c.observation_policy.reference_price_bridge = true;
    c.observation_policy.current_open_interest_bridge = true;
    let old = port.apply(c.clone()).unwrap();
    c.leverage = 2.0;
    let current = port.apply(c).unwrap();
    let f = Fixture::from_settings(port, current.clone());
    let e = with_context(&old, true, 7, 100);
    let time = e.mark.unwrap().frame.receive_time_us;
    f.send(e);
    let s = f.wait_mark(time);
    let identity = s.reference.unwrap().mark.unwrap().fact.identity.source;
    assert_eq!(identity.source_generation, 7);
    assert_eq!(identity.settings_revision, current.revision());
    assert_eq!(identity.settings_fingerprint, current.fingerprint());
}
