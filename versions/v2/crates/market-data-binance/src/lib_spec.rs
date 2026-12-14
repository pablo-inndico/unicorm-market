use super::*;
use std::time::Duration;
use v2_runtime_core::{
    AggressorSide, AggressorTradeEvent, BookApplyOutcome, BookDepth, BookValidity, DepthDelta,
    DepthSnapshot, LiquidationEvent, LocalOrderBook, MarketEvent, ReferencePriceEvent, TradeEvent,
};

#[path = "normal_compatibility_spec.rs"]
mod normal_compatibility_spec;

#[test]
fn source_provenance_rotates_as_one_complete_pair() {
    let authority = SourceProvenanceAuthority::new(7, 70);
    assert_eq!(authority.load(), SourceProvenance::new(7, 70));

    authority.update(8, 80);

    assert_eq!(authority.load(), SourceProvenance::new(8, 80));
}

#[test]
fn concurrent_source_provenance_reads_never_observe_a_torn_pair() {
    let authority = SourceProvenanceAuthority::new(0, !0_u64);
    let writer = authority.clone();
    let writer = std::thread::spawn(move || {
        for revision in 1..=100_000_u64 {
            writer.update(revision, !revision);
        }
    });
    let readers = (0..4)
        .map(|_| {
            let reader = authority.clone();
            std::thread::spawn(move || {
                for _ in 0..200_000 {
                    let value = reader.load();
                    assert_eq!(value.source_fingerprint, !value.source_revision);
                }
            })
        })
        .collect::<Vec<_>>();

    writer.join().expect("provenance writer");
    for reader in readers {
        reader.join().expect("provenance reader");
    }
}

#[test]
fn one_aggregate_trade_envelope_uses_one_provenance_sample_during_rotation() {
    let config = aggregate_trade_config(FuturesMarketFamily::UsdM, "BTCUSDT", "BTCUSDT");
    let authority = SourceProvenanceAuthority::new(0, !0_u64);
    let writer = authority.clone();
    let writer = std::thread::spawn(move || {
        for revision in 1..=200_000_u64 {
            writer.update(revision, !revision);
        }
    });
    let payload = r#"{"e":"aggTrade","E":1700000000000,"s":"BTCUSDT","ps":"BTCUSDT","st":1,"a":91,"p":"100.5","q":"2","nq":"1.5","m":false}"#;

    for _ in 0..100_000 {
        let parsed = parse_event_with_companion(
            payload,
            1_700_000_000_001_000,
            &config,
            3,
            v2_runtime_core::InstrumentGrid::decimal_atoms(),
            &authority,
        )
        .unwrap()
        .unwrap();
        let MarketEvent::AggressorTrade(canonical) = parsed.event else {
            panic!("expected canonical aggregate trade");
        };
        let AggregateTradeCompanionDisposition::Available(companion) = parsed.companion else {
            panic!("expected aggregate-trade companion");
        };
        assert_eq!(
            (
                canonical.source.source_revision,
                canonical.source.source_fingerprint
            ),
            (companion.source_revision, companion.source_fingerprint),
            "canonical and companion projections must share one provenance sample"
        );
    }

    writer.join().expect("provenance writer");
}

#[test]
fn every_normalization_boundary_reads_the_rotated_shared_provenance() {
    let authority = SourceProvenanceAuthority::new(7, 70);
    authority.update(8, 80);
    let current = authority.load();
    let futures = parse_event_with_grid(
        r#"{"e":"aggTrade","E":1700000000000,"s":"BTCUSDT","a":91,"p":"100.5","q":"2","m":false}"#,
        1_700_000_000_001_000,
        current.source_revision,
        current.source_fingerprint,
        1,
        v2_runtime_core::InstrumentGrid::decimal_atoms(),
    )
    .unwrap()
    .unwrap();
    let spot = spot_adapter::parse_stream_event_with_provenance(
        r#"{"e":"aggTrade","E":1700000000000,"s":"BTCUSDT","a":4,"p":"99.5","q":"1","m":true}"#,
        1_700_000_000_001_000,
        &authority,
    )
    .unwrap()
    .unwrap();
    let interest = open_interest::parse_sample_with_provenance(
        r#"{"symbol":"BTCUSDT","openInterest":"123.5","time":1700000000000}"#,
        1_700_000_000_001_000,
        9,
        5_000_000,
        Some(5_100_000),
        false,
        &authority,
    )
    .unwrap();

    for event in [futures, spot, interest] {
        let source = match event {
            MarketEvent::AggressorTrade(value) => value.source,
            MarketEvent::SpotTrade(value) => value.source,
            MarketEvent::OpenInterest(value) => value.source,
            _ => panic!("expected provenance-bearing event"),
        };
        assert_eq!(source.source_revision, 8);
        assert_eq!(source.source_fingerprint, 80);
    }
}

fn aggregate_trade_config(family: FuturesMarketFamily, symbol: &str, pair: &str) -> AdapterConfig {
    let mut config = AdapterConfig::btcusdt_market();
    config.market_family = family;
    config.symbol = symbol.to_owned();
    config.pair = pair.to_owned();
    config.source_revision = 8;
    config.source_fingerprint = 80;
    config
}

#[test]
fn aggregate_trade_companion_preserves_verified_identity_quantities_and_maker_semantics() {
    let config = aggregate_trade_config(FuturesMarketFamily::UsdM, "BTCUSDT", "BTCUSDT");
    let authority = SourceProvenanceAuthority::new(8, 80);
    let parsed = parse_event_with_companion(
        r#"{"e":"aggTrade","E":1700000000000,"s":"BTCUSDT","ps":"BTCUSDT","st":1,"a":91,"p":"100.5","q":"2","nq":"1.5","m":false}"#,
        1_700_000_000_001_000,
        &config,
        3,
        v2_runtime_core::InstrumentGrid::decimal_atoms(),
        &authority,
    )
    .unwrap()
    .unwrap();
    assert!(matches!(parsed.event, MarketEvent::AggressorTrade(_)));
    let AggregateTradeCompanionDisposition::Available(companion) = parsed.companion else {
        panic!("expected rich aggregate-trade companion");
    };
    assert_eq!(companion.market_family, FuturesMarketFamily::UsdM);
    assert_eq!(
        companion.identity_provenance,
        AggregateTradeIdentityProvenance::PayloadVerified
    );
    assert_eq!(companion.aggregate_id, 91);
    assert_eq!(companion.total_quantity, 2.0);
    assert_eq!(companion.non_rpi_quantity, Some(1.5));
    assert!(!companion.buyer_is_maker);
    assert_eq!(companion.source_generation, 3);
    assert_eq!(companion.source_revision, 8);
    assert_eq!(companion.source_fingerprint, 80);
}

#[test]
fn aggregate_trade_companion_accepts_current_missing_identity_and_nq_as_limited() {
    let config = aggregate_trade_config(FuturesMarketFamily::UsdM, "BTCUSDT", "BTCUSDT");
    let authority = SourceProvenanceAuthority::new(8, 80);
    let parsed = parse_event_with_companion(
        r#"{"e":"aggTrade","E":1700000000000,"s":"BTCUSDT","a":91,"p":"100.5","q":"2","m":true}"#,
        1_700_000_000_001_000,
        &config,
        3,
        v2_runtime_core::InstrumentGrid::decimal_atoms(),
        &authority,
    )
    .unwrap()
    .unwrap();
    let AggregateTradeCompanionDisposition::Available(companion) = parsed.companion else {
        panic!("missing optional provider fields must remain compatible");
    };
    assert_eq!(
        companion.identity_provenance,
        AggregateTradeIdentityProvenance::RouteConfigured
    );
    assert!(companion.payload_identity_missing);
    assert_eq!(companion.non_rpi_quantity, None);
    assert!(companion.buyer_is_maker);
}

#[test]
fn aggregate_trade_companion_rejects_family_or_pair_mismatch_without_rejecting_canonical_event() {
    let config = aggregate_trade_config(FuturesMarketFamily::UsdM, "BTCUSDT", "BTCUSDT");
    let authority = SourceProvenanceAuthority::new(8, 80);
    for payload in [
        r#"{"e":"aggTrade","E":1,"s":"BTCUSDT","ps":"BTCUSDT","st":2,"a":1,"p":"100","q":"1","nq":"1","m":false}"#,
        r#"{"e":"aggTrade","E":1,"s":"BTCUSDT","ps":"ETHUSDT","st":1,"a":1,"p":"100","q":"1","nq":"1","m":false}"#,
    ] {
        let parsed = parse_event_with_companion(
            payload,
            2_000,
            &config,
            3,
            v2_runtime_core::InstrumentGrid::decimal_atoms(),
            &authority,
        )
        .unwrap()
        .unwrap();
        assert!(matches!(parsed.event, MarketEvent::AggressorTrade(_)));
        let AggregateTradeCompanionDisposition::Rejected(boundary) = parsed.companion else {
            panic!("expected identity rejection");
        };
        assert_eq!(boundary.reason, AggregateTradeRejection::IdentityMismatch);
        assert_eq!(boundary.market_family, FuturesMarketFamily::UsdM);
        assert_eq!(boundary.source_generation, 3);
    }
}

#[test]
fn aggregate_trade_companion_supports_route_authoritative_coin_m_fixtures() {
    let config = aggregate_trade_config(FuturesMarketFamily::CoinM, "BTCUSD_PERP", "BTCUSD");
    let authority = SourceProvenanceAuthority::new(8, 80);
    let parsed = parse_event_with_companion(
        r#"{"e":"aggTrade","E":1,"s":"BTCUSD_PERP","ps":"BTCUSD","st":2,"a":1,"p":"100","q":"1","nq":"0.75","m":false}"#,
        2_000,
        &config,
        3,
        v2_runtime_core::InstrumentGrid::decimal_atoms(),
        &authority,
    )
    .unwrap()
    .unwrap();
    let AggregateTradeCompanionDisposition::Available(companion) = parsed.companion else {
        panic!("expected COIN-M companion");
    };
    assert_eq!(companion.market_family, FuturesMarketFamily::CoinM);
}

#[test]
fn aggregate_trade_companion_rejects_invalid_or_impossible_quantities() {
    let config = aggregate_trade_config(FuturesMarketFamily::UsdM, "BTCUSDT", "BTCUSDT");
    let authority = SourceProvenanceAuthority::new(8, 80);
    for payload in [
        r#"{"e":"aggTrade","E":1,"s":"BTCUSDT","a":1,"p":"100","q":"1","nq":"2","m":false}"#,
        r#"{"e":"aggTrade","E":1,"s":"BTCUSDT","a":1,"p":"100","q":"1","nq":"NaN","m":false}"#,
        r#"{"e":"aggTrade","E":1,"s":"BTCUSDT","a":1,"p":"100","q":"1","nq":"abc","m":false}"#,
        r#"{"e":"aggTrade","E":1,"s":"BTCUSDT","a":1,"p":"100","q":"-1","nq":"0","m":false}"#,
    ] {
        let parsed = parse_event_with_companion(
            payload,
            2_000,
            &config,
            3,
            v2_runtime_core::InstrumentGrid::decimal_atoms(),
            &authority,
        )
        .unwrap()
        .unwrap();
        let AggregateTradeCompanionDisposition::Rejected(boundary) = parsed.companion else {
            panic!("expected quantity rejection");
        };
        assert_eq!(boundary.reason, AggregateTradeRejection::InvalidQuantity);
    }
    assert!(
        parse_event_with_companion(
            r#"{"e":"aggTrade","E":1,"s":"BTCUSDT","a":1,"p":"100","q":"abc","nq":"0","m":false}"#,
            2_000,
            &config,
            3,
            v2_runtime_core::InstrumentGrid::decimal_atoms(),
            &authority,
        )
        .is_err(),
        "malformed canonical q must retain the frozen parser rejection"
    );
}

#[test]
fn aggregate_trade_companion_rejects_unknown_family_without_redirecting_the_event() {
    let config = aggregate_trade_config(FuturesMarketFamily::UsdM, "BTCUSDT", "BTCUSDT");
    let authority = SourceProvenanceAuthority::new(8, 80);
    let parsed = parse_event_with_companion(
        r#"{"e":"aggTrade","E":1,"s":"BTCUSDT","st":9,"a":1,"p":"100","q":"1","nq":"1","m":false}"#,
        2_000,
        &config,
        3,
        v2_runtime_core::InstrumentGrid::decimal_atoms(),
        &authority,
    )
    .unwrap()
    .unwrap();
    assert!(matches!(parsed.event, MarketEvent::AggressorTrade(_)));
    let AggregateTradeCompanionDisposition::Rejected(boundary) = parsed.companion else {
        panic!("expected identity rejection");
    };
    assert_eq!(boundary.reason, AggregateTradeRejection::IdentityMismatch);
}

#[test]
fn companion_projection_preserves_the_exact_frozen_canonical_trade_projection() {
    let config = aggregate_trade_config(FuturesMarketFamily::UsdM, "BTCUSDT", "BTCUSDT");
    let authority = SourceProvenanceAuthority::new(8, 80);
    for payload in [
        r#"{"e":"aggTrade","E":1,"s":"BTCUSDT","st":1,"ps":"BTCUSDT","a":1,"p":"100","q":"1","nq":"0.5","m":false}"#,
        r#"{"e":"aggTrade","E":1,"s":"BTCUSDT","a":1,"p":"100","q":"1","m":true}"#,
        r#"{"e":"aggTrade","E":1,"s":"BTCUSDT","st":2,"a":1,"p":"100","q":"1","nq":"1","m":false}"#,
    ] {
        let frozen = parse_event_with_grid(
            payload,
            2_000,
            8,
            80,
            3,
            v2_runtime_core::InstrumentGrid::decimal_atoms(),
        )
        .unwrap()
        .unwrap();
        let projected = parse_event_with_companion(
            payload,
            2_000,
            &config,
            3,
            v2_runtime_core::InstrumentGrid::decimal_atoms(),
            &authority,
        )
        .unwrap()
        .unwrap();
        assert_eq!(projected.event, frozen);
    }
}

#[test]
fn futures_queue_admits_or_rejects_canonical_and_companion_as_one_envelope() {
    let config = aggregate_trade_config(FuturesMarketFamily::UsdM, "BTCUSDT", "BTCUSDT");
    let authority = SourceProvenanceAuthority::new(8, 80);
    let parsed = parse_event_with_companion(
        r#"{"e":"aggTrade","E":1,"s":"BTCUSDT","st":1,"ps":"BTCUSDT","a":1,"p":"100","q":"2","nq":"1","m":false}"#,
        2_000,
        &config,
        3,
        v2_runtime_core::InstrumentGrid::decimal_atoms(),
        &authority,
    )
    .unwrap()
    .unwrap();
    let (sender, receiver) = std::sync::mpsc::sync_channel(1);
    let telemetry = AdapterTelemetry::default();
    telemetry
        .capacity
        .store(1, std::sync::atomic::Ordering::Relaxed);

    assert_eq!(
        publish_futures_event(&sender, parsed.clone(), &telemetry),
        PublicationAdmission::Accepted
    );
    assert_eq!(
        publish_futures_event(&sender, parsed.clone(), &telemetry),
        PublicationAdmission::Full
    );
    assert_eq!(receiver.try_recv().unwrap(), parsed);
    assert!(receiver.try_recv().is_err());
    assert_eq!(
        telemetry.drops.load(std::sync::atomic::Ordering::Relaxed),
        1
    );
}

#[test]
fn parses_combined_trade_without_leaking_exchange_payload() {
    let event = parse_event(
        r#"{"stream":"btcusdt@trade","data":{"e":"trade","E":1700000000000,"s":"BTCUSDT","t":9,"p":"100.5","q":"0.2"}}"#,
        1_700_000_000_001_000,
    )
    .expect("valid payload")
    .expect("trade event");
    assert!(matches!(
        event,
        MarketEvent::Trade(TradeEvent { trade_id: 9, .. })
    ));
}

#[test]
fn parses_depth_sequence_and_levels() {
    let event = parse_event(
        r#"{"e":"depthUpdate","E":1700000000000,"s":"BTCUSDT","U":10,"u":11,"pu":9,"b":[["100.0","2"]],"a":[["101.0","3"]]}"#,
        1_700_000_000_001_000,
    )
    .expect("valid payload")
    .expect("depth event");
    match event {
        MarketEvent::Depth(delta) => {
            assert_eq!(delta.first_update_id, 10);
            assert_eq!(delta.final_update_id, 11);
            assert_eq!(delta.previous_final_update_id, Some(9));
            assert_eq!(delta.source_generation, 1);
            assert_eq!(delta.bids[0].quantity.0, 200_000_000);
        }
        _ => panic!("expected depth"),
    }
}

#[test]
fn configured_symbol_is_checked_before_adapter_sequence_admission() {
    let event = parse_event(
        r#"{"e":"depthUpdate","E":1,"s":"ETHUSDT","U":10,"u":11,"pu":9,"b":[],"a":[]}"#,
        2_000,
    )
    .unwrap()
    .unwrap();
    assert!(!event_matches_symbol(&event, "BTCUSDT"));
    assert!(event_matches_symbol(&event, "ethusdt"));
}

#[test]
fn depth_parser_rejects_missing_pu_contradictory_ids_and_off_grid_levels() {
    let grid = v2_runtime_core::InstrumentGrid::from_increments("0.10", "0.001").unwrap();
    let missing = r#"{"e":"depthUpdate","E":1,"s":"BTCUSDT","U":10,"u":11,"b":[],"a":[]}"#;
    assert!(parse_event_with_grid(missing, 2_000, 1, 2, 3, grid).is_err());
    let contradictory =
        r#"{"e":"depthUpdate","E":1,"s":"BTCUSDT","U":12,"u":11,"pu":10,"b":[],"a":[]}"#;
    assert!(parse_event_with_grid(contradictory, 2_000, 1, 2, 3, grid).is_err());
    let off_grid = r#"{"e":"depthUpdate","E":1,"s":"BTCUSDT","U":10,"u":11,"pu":9,"b":[["100.01","0.001"]],"a":[]}"#;
    assert!(parse_event_with_grid(off_grid, 2_000, 1, 2, 3, grid).is_err());
}

#[test]
fn exchange_info_defines_the_exact_instrument_grid() {
    let payload = serde_json::json!({"symbols":[{"symbol":"BTCUSDT","filters":[
        {"filterType":"PRICE_FILTER","tickSize":"0.10"},
        {"filterType":"LOT_SIZE","stepSize":"0.001"}
    ]}]});
    let grid = parse_instrument_grid("btcusdt", &payload).unwrap();
    let level = grid.parse_exact_level("100.20", "0.003").unwrap();
    assert_eq!(level.price.0, 1_002);
}

#[test]
fn bounded_publication_reports_full_without_blocking_or_hiding_loss() {
    let (sender, _receiver) = std::sync::mpsc::sync_channel(1);
    let telemetry = AdapterTelemetry::default();
    telemetry
        .capacity
        .store(1, std::sync::atomic::Ordering::Relaxed);
    let event = MarketEvent::Trade(TradeEvent {
        symbol: "BTCUSDT".to_owned(),
        trade_id: 1,
        price: 100.0,
        quantity: 1.0,
        exchange_time_us: 1,
        received_time_us: 2,
    });
    assert_eq!(
        publish_event(&sender, event.clone(), &telemetry),
        PublicationAdmission::Accepted
    );
    assert_eq!(
        publish_event(&sender, event, &telemetry),
        PublicationAdmission::Full
    );
    assert_eq!(
        telemetry.drops.load(std::sync::atomic::Ordering::Relaxed),
        1
    );
}

#[test]
fn depth_saturation_retries_with_a_new_generation_and_recovers_from_snapshot() {
    let mut config = AdapterConfig::btcusdt();
    config.reconnect_limit = 2;
    config.reconnect_backoff = Duration::ZERO;
    let telemetry = AdapterTelemetry::default();
    telemetry
        .capacity
        .store(1, std::sync::atomic::Ordering::Relaxed);
    let stop = std::sync::atomic::AtomicBool::new(false);
    let (sender, receiver) = std::sync::mpsc::sync_channel(1);
    let grid = v2_runtime_core::InstrumentGrid::decimal_atoms();
    let initial = DepthSnapshot {
        symbol: "BTCUSDT".to_owned(),
        last_update_id: 100,
        source_generation: 1,
        grid,
        bids: vec![grid.parse_exact_level("100", "1").unwrap()],
        asks: vec![grid.parse_exact_level("101", "1").unwrap()],
        exchange_time_us: 100,
        received_time_us: 100,
    };
    let mut book = LocalOrderBook::new("BTCUSDT", BookDepth::L20);
    assert_eq!(
        book.apply_snapshot_event(&initial),
        BookApplyOutcome::Applied
    );

    publish_futures_event(
        &sender,
        ParsedFuturesEvent {
        source_time: None,
            mark: None,
            event: MarketEvent::Trade(TradeEvent {
                symbol: "BTCUSDT".to_owned(),
                trade_id: 1,
                price: 100.5,
                quantity: 1.0,
                exchange_time_us: 101,
                received_time_us: 101,
            }),
            companion: AggregateTradeCompanionDisposition::NotApplicable,
            liquidation: None,
        },
        &telemetry,
    );
    let mut generations = Vec::new();
    futures_worker::run_recovery_attempts(&config, &stop, &telemetry, |generation| {
        generations.push(generation);
        if generation == 1 {
            return futures_worker::admit_depth(
                &sender,
                MarketEvent::Depth(DepthDelta {
                    symbol: "BTCUSDT".to_owned(),
                    first_update_id: 101,
                    final_update_id: 101,
                    previous_final_update_id: Some(100),
                    source_generation: 1,
                    grid,
                    bids: vec![grid.parse_exact_level("100", "2").unwrap()],
                    asks: vec![],
                    exchange_time_us: 102,
                    received_time_us: 102,
                }),
                &telemetry,
            );
        }
        receiver.try_recv().expect("drain saturated queue");
        futures_worker::admit_depth(
            &sender,
            MarketEvent::DepthSnapshot(DepthSnapshot {
                symbol: "BTCUSDT".to_owned(),
                last_update_id: 200,
                source_generation: generation,
                grid,
                bids: vec![grid.parse_exact_level("100", "3").unwrap()],
                asks: vec![grid.parse_exact_level("101", "3").unwrap()],
                exchange_time_us: 200,
                received_time_us: 200,
            }),
            &telemetry,
        )
    });

    assert_eq!(generations, vec![1, 2]);
    assert_eq!(
        telemetry.drops.load(std::sync::atomic::Ordering::Relaxed),
        1
    );
    assert_eq!(
        telemetry
            .loss_boundaries
            .load(std::sync::atomic::Ordering::Relaxed),
        1
    );
    assert_eq!(
        telemetry
            .loss_source_generation
            .load(std::sync::atomic::Ordering::Relaxed),
        1
    );
    assert_eq!(
        telemetry
            .loss_first_update_id
            .load(std::sync::atomic::Ordering::Relaxed),
        101
    );
    assert_eq!(
        telemetry
            .loss_final_update_id
            .load(std::sync::atomic::Ordering::Relaxed),
        101
    );
    assert_eq!(
        telemetry
            .loss_previous_final_update_id
            .load(std::sync::atomic::Ordering::Relaxed),
        100
    );
    let boundaries = telemetry.drain_loss_boundaries();
    assert_eq!(boundaries.len(), 1);
    assert_eq!(boundaries[0].boundary_id, 1);
    assert_eq!(boundaries[0].source_generation, 1);
    assert_eq!(boundaries[0].first_update_id, 101);
    assert_eq!(boundaries[0].final_update_id, 101);
    assert_eq!(boundaries[0].previous_final_update_id, Some(100));
    assert!(book.invalidate_active_generation("depth admission queue full"));
    assert_eq!(book.validity(), BookValidity::GapDetected);
    let recovered = receiver.try_recv().expect("fresh recovery snapshot");
    let MarketEvent::DepthSnapshot(recovered) = recovered.event else {
        panic!("expected recovery snapshot");
    };
    assert_eq!(
        book.apply_snapshot_event(&recovered),
        BookApplyOutcome::Applied
    );
    assert_eq!(book.validity(), BookValidity::Valid);
    assert_eq!(book.snapshot().source_generation, 2);
    assert_eq!(book.snapshot().bids[0].quantity, 3.0);
}

#[test]
fn transport_parse_snapshot_disconnect_and_sequence_failures_retry_with_bounds() {
    let mut config = AdapterConfig::btcusdt();
    config.reconnect_limit = 4;
    config.reconnect_backoff = Duration::ZERO;
    let telemetry = AdapterTelemetry::default();
    let stop = std::sync::atomic::AtomicBool::new(false);
    let mut failures = vec![
        futures_worker::Failure::sequence("gap"),
        futures_worker::Failure::disconnected(),
        futures_worker::Failure::snapshot("snapshot timeout".to_owned()),
        futures_worker::Failure::parse("malformed payload".to_owned()),
        futures_worker::Failure::transport("socket closed".to_owned()),
    ];
    let mut generations = Vec::new();

    futures_worker::run_recovery_attempts(&config, &stop, &telemetry, |generation| {
        generations.push(generation);
        Err(failures.pop().expect("one scripted failure per attempt"))
    });

    assert_eq!(generations, vec![1, 2, 3, 4, 5]);
    assert_eq!(
        telemetry
            .recovery_attempts
            .load(std::sync::atomic::Ordering::Relaxed),
        5
    );
    assert_eq!(
        telemetry
            .reconnects
            .load(std::sync::atomic::Ordering::Relaxed),
        5
    );
    assert_eq!(
        telemetry
            .loss_boundaries
            .load(std::sync::atomic::Ordering::Relaxed),
        5
    );
    assert_eq!(
        telemetry
            .source_generation
            .load(std::sync::atomic::Ordering::Relaxed),
        5
    );
    let boundaries = telemetry.drain_loss_boundaries();
    assert_eq!(boundaries.len(), 5);
    assert_eq!(
        boundaries
            .iter()
            .map(|boundary| boundary.boundary_id)
            .collect::<Vec<_>>(),
        vec![1, 2, 3, 4, 5]
    );
    assert_eq!(
        boundaries
            .iter()
            .map(|boundary| boundary.source_generation)
            .collect::<Vec<_>>(),
        vec![1, 2, 3, 4, 5]
    );
}

#[test]
fn adapter_loss_lineage_is_fixed_capacity_and_overflow_is_explicit() {
    let mut config = AdapterConfig::btcusdt();
    config.reconnect_limit = 299;
    config.reconnect_backoff = Duration::ZERO;
    let telemetry = AdapterTelemetry::default();
    let stop = std::sync::atomic::AtomicBool::new(false);

    futures_worker::run_recovery_attempts(&config, &stop, &telemetry, |_| {
        Err(futures_worker::Failure::transport("scripted".to_owned()))
    });

    assert_eq!(telemetry.drain_loss_boundaries().len(), 256);
    assert_eq!(
        telemetry
            .loss_lineage_overflows
            .load(std::sync::atomic::Ordering::Relaxed),
        44
    );
}

#[test]
fn recreated_adapter_starts_strictly_after_the_canonical_generation_floor() {
    let mut config = AdapterConfig::btcusdt();
    config.generation_floor = 41;
    config.reconnect_limit = 0;
    config.reconnect_backoff = Duration::ZERO;
    let telemetry = AdapterTelemetry::default();
    let stop = std::sync::atomic::AtomicBool::new(false);
    let mut observed = Vec::new();

    futures_worker::run_recovery_attempts(&config, &stop, &telemetry, |generation| {
        observed.push(generation);
        Ok(())
    });

    assert_eq!(observed, vec![42]);
    assert_eq!(
        telemetry
            .source_generation
            .load(std::sync::atomic::Ordering::Relaxed),
        42
    );
}

#[test]
fn overlapping_adapter_lifecycles_share_one_monotonic_generation_clock() {
    let clock = SourceGenerationClock::with_floor(41);
    let barrier = std::sync::Arc::new(std::sync::Barrier::new(3));
    let generations = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let mut workers = Vec::new();
    for _ in 0..2 {
        let clock = clock.clone();
        let barrier = std::sync::Arc::clone(&barrier);
        let generations = std::sync::Arc::clone(&generations);
        workers.push(std::thread::spawn(move || {
            barrier.wait();
            generations.lock().unwrap().push(clock.next_after(41));
        }));
    }
    barrier.wait();
    for worker in workers {
        worker.join().unwrap();
    }
    let mut observed = generations.lock().unwrap().clone();
    observed.sort_unstable();
    assert_eq!(observed, vec![42, 43]);
    assert_eq!(clock.high_water(), 43);
}

#[test]
fn admitted_depth_telemetry_preserves_actual_u_u_and_pu() {
    let telemetry = AdapterTelemetry::default();
    crate::record_admitted_depth(&telemetry, 150, 175, Some(149));
    assert_eq!(
        telemetry
            .last_first_update_id
            .load(std::sync::atomic::Ordering::Relaxed),
        150
    );
    assert_eq!(
        telemetry
            .last_final_update_id
            .load(std::sync::atomic::Ordering::Relaxed),
        175
    );
    assert_eq!(
        telemetry
            .last_previous_final_update_id
            .load(std::sync::atomic::Ordering::Relaxed),
        149
    );
}

#[test]
fn snapshot_bridge_uses_u_overlap_before_enforcing_pu_continuity() {
    assert!(futures_worker::depth_sequence_admitted(
        100,
        true,
        99,
        101,
        Some(97)
    ));
    assert!(futures_worker::depth_sequence_admitted(
        101,
        false,
        102,
        103,
        Some(101)
    ));
    assert!(!futures_worker::depth_sequence_admitted(
        103,
        false,
        104,
        105,
        Some(102)
    ));
}

#[test]
fn unsupported_control_payload_is_not_market_authority() {
    assert_eq!(parse_event(r#"{"result":null,"id":1}"#, 1).unwrap(), None);
}

#[test]
fn parses_initial_snapshot_for_book_recovery() {
    let payload = serde_json::json!({
        "lastUpdateId": 10,
        "bids": [["100.0", "2"]],
        "asks": [["101.0", "3"]]
    });
    let snapshot = parse_snapshot("btcusdt", &payload, 1_000).expect("snapshot");
    assert_eq!(snapshot.symbol, "BTCUSDT");
    assert_eq!(snapshot.last_update_id, 10);
    assert_eq!(snapshot.asks[0].quantity.0, 300_000_000);
}

#[test]
fn parses_futures_aggressor_reference_and_partial_liquidation_contracts() {
    let trade = parse_event_with_source(
        r#"{"e":"aggTrade","E":1700000000000,"s":"BTCUSDT","a":91,"p":"100.5","q":"2","m":false}"#,
        1_700_000_000_001_000,
        7,
        11,
    )
    .unwrap()
    .unwrap();
    assert!(matches!(
        trade,
        MarketEvent::AggressorTrade(AggressorTradeEvent {
            side: AggressorSide::Buy,
            ..
        })
    ));

    let reference = parse_event_with_source(
        r#"{"e":"markPriceUpdate","E":1700000000000,"s":"BTCUSDT","p":"101","i":"100","P":"100.5","r":"0.0001","T":1700003600000}"#,
        1_700_000_000_001_000,
        7,
        11,
    )
    .unwrap()
    .unwrap();
    assert!(matches!(
        reference,
        MarketEvent::ReferencePrice(ReferencePriceEvent {
            index_price: Some(100.0),
            ..
        })
    ));

    let liquidation = parse_event_with_source(
        r#"{"e":"forceOrder","E":1700000000000,"o":{"s":"BTCUSDT","S":"SELL","p":"99","q":"3","z":"1","T":1700000000000}}"#,
        1_700_000_000_001_000,
        7,
        11,
    )
    .unwrap()
    .unwrap();
    assert!(matches!(
        liquidation,
        MarketEvent::Liquidation(LiquidationEvent {
            partial_coverage: true,
            ..
        })
    ));
}

#[test]
fn parses_spot_reference_and_sampled_open_interest_with_provenance() {
    let spot = parse_spot_event(
        r#"{"e":"aggTrade","E":1700000000000,"s":"BTCUSDT","a":4,"p":"99.5","q":"1","m":true}"#,
        1_700_000_000_001_000,
        7,
        11,
    )
    .unwrap()
    .unwrap();
    assert!(matches!(spot, MarketEvent::SpotTrade(_)));

    let interest = parse_open_interest(
        r#"{"symbol":"BTCUSDT","openInterest":"123.5","time":1700000000000}"#,
        1_700_000_000_001_000,
        9,
        5_000_000,
        Some(5_100_000),
        7,
        11,
        false,
    )
    .unwrap();
    match interest {
        MarketEvent::OpenInterest(sample) => {
            assert_eq!(sample.source.sequence, 9);
            assert_eq!(sample.source.source_revision, 7);
            assert_eq!(sample.observed_cadence_us, Some(5_100_000));
        }
        _ => panic!("expected open-interest sample"),
    }
}

#[test]
fn open_interest_backoff_is_bounded_and_monotonic() {
    let base = Duration::from_millis(250);
    let maximum = Duration::from_secs(2);
    assert_eq!(bounded_backoff(base, 1, maximum), base);
    assert_eq!(bounded_backoff(base, 4, maximum), Duration::from_secs(1));
    assert_eq!(bounded_backoff(base, 100, maximum), maximum);
}

#[test]
fn future_source_clock_is_rejected_instead_of_reported_as_zero_lag() {
    let event = MarketEvent::Trade(TradeEvent {
        symbol: "BTCUSDT".to_owned(),
        trade_id: 1,
        price: 100.0,
        quantity: 1.0,
        exchange_time_us: 101,
        received_time_us: 100,
    });
    assert_eq!(event_receive_lag(&event), None);
}

#[test]
fn subscription_contract_uses_streaming_sources_only() {
    assert_eq!(Subscription::Depth.route(), FuturesStreamRoute::Public);
    assert_eq!(Subscription::Trades.route(), FuturesStreamRoute::Market);
    assert_eq!(Subscription::MarkPrice.route(), FuturesStreamRoute::Market);
    assert_eq!(Subscription::Funding.route(), FuturesStreamRoute::Market);
    assert_eq!(
        Subscription::Liquidations.route(),
        FuturesStreamRoute::Market
    );
    assert_eq!(
        Subscription::Trades.stream_name("BTCUSDT"),
        "btcusdt@aggTrade"
    );
    assert_eq!(
        Subscription::Depth.stream_name("BTCUSDT"),
        "btcusdt@depth@100ms"
    );
    assert_eq!(
        Subscription::Liquidations.stream_name("BTCUSDT"),
        "btcusdt@forceOrder"
    );
    assert_eq!(
        unique_stream_names(&[Subscription::MarkPrice, Subscription::Funding], "BTCUSDT"),
        vec!["btcusdt@markPrice@1s"]
    );

    let public = AdapterConfig::btcusdt();
    let market = AdapterConfig::btcusdt_market();
    assert_eq!(public.route, FuturesStreamRoute::Public);
    assert_eq!(public.endpoint, "wss://fstream.binance.com/public/stream");
    assert_eq!(public.subscriptions, vec![Subscription::Depth]);
    assert_eq!(market.route, FuturesStreamRoute::Market);
    assert_eq!(market.endpoint, "wss://fstream.binance.com/market/stream");
    assert_eq!(
        market.subscriptions,
        vec![
            Subscription::Trades,
            Subscription::MarkPrice,
            Subscription::Liquidations,
        ]
    );
}

#[test]
fn adapter_rejects_a_subscription_on_the_wrong_futures_route_before_network_work() {
    let mut config = AdapterConfig::btcusdt();
    config.subscriptions.push(Subscription::Trades);
    let error = match BinancePublicAdapter::start(config) {
        Ok(_) => panic!("mixed Futures routes must be rejected"),
        Err(error) => error,
    };
    assert_eq!(
        error,
        "subscription does not belong to configured futures route"
    );
}

#[test]
fn adapter_rejects_an_invalid_route_pair_before_network_work() {
    let mut config = AdapterConfig::btcusdt_market();
    config.pair = "btc/usdt".to_owned();
    assert!(BinancePublicAdapter::start(config).is_err());
}

#[test]
#[ignore = "requires credential-free Binance public network access"]
fn credential_free_futures_spot_and_open_interest_smoke() {
    let mut public_config = AdapterConfig::btcusdt();
    public_config.channel_capacity = 64;
    let mut market_config = AdapterConfig::btcusdt_market();
    market_config.channel_capacity = 64;
    let mut spot_config = SpotAdapterConfig::btcusdt();
    spot_config.channel_capacity = 64;
    let mut interest_config = OpenInterestConfig::btcusdt();
    interest_config.cadence = Duration::from_secs(1);
    let mut public = BinancePublicAdapter::start(public_config).expect("futures public adapter");
    let mut market = BinancePublicAdapter::start(market_config).expect("futures market adapter");
    let mut spot = BinanceSpotAdapter::start(spot_config).expect("spot adapter");
    let interest = OpenInterestPoller::start(interest_config).expect("open-interest poller");
    let started = std::time::Instant::now();
    let deadline = std::time::Instant::now() + Duration::from_secs(20);
    let mut saw_public_depth = false;
    let mut depth_deltas = 0_u64;
    let mut deepest_snapshot = 0_usize;
    let mut depth_cursor = std::collections::BTreeMap::<u64, (u64, bool)>::new();
    let mut canonical = LocalOrderBook::new("BTCUSDT", BookDepth::L20);
    let mut saw_aggressor_trade = false;
    let mut saw_trade_companion = false;
    let mut saw_reference_price = false;
    let mut saw_spot = false;
    let mut saw_interest = false;
    while std::time::Instant::now() < deadline {
        if let Some(event) = public.poll().ok().flatten() {
            match event {
                MarketEvent::DepthSnapshot(snapshot) => {
                    saw_public_depth = true;
                    deepest_snapshot =
                        deepest_snapshot.max(snapshot.bids.len().min(snapshot.asks.len()));
                    assert_eq!(
                        canonical.apply_snapshot_event(&snapshot),
                        BookApplyOutcome::Applied,
                        "live snapshot rejected: {:?}",
                        canonical.snapshot().loss_reason
                    );
                    depth_cursor
                        .insert(snapshot.source_generation, (snapshot.last_update_id, true));
                }
                MarketEvent::Depth(delta) => {
                    saw_public_depth = true;
                    let cursor = depth_cursor
                        .get_mut(&delta.source_generation)
                        .expect("delta generation must begin with a snapshot");
                    if cursor.1 {
                        assert!(delta.first_update_id <= cursor.0);
                        assert!(delta.final_update_id >= cursor.0);
                        cursor.1 = false;
                    } else {
                        assert_eq!(delta.previous_final_update_id, Some(cursor.0));
                    }
                    cursor.0 = delta.final_update_id;
                    assert_eq!(
                        canonical.apply_delta(&delta),
                        BookApplyOutcome::Applied,
                        "live delta rejected: {:?}",
                        canonical.snapshot().loss_reason
                    );
                    depth_deltas += 1;
                }
                _ => {}
            }
        }
        if let Some(envelope) = market.poll_with_companion().ok().flatten() {
            if matches!(&envelope.event, MarketEvent::AggressorTrade(_)) {
                saw_aggressor_trade = true;
                let AggregateTradeCompanionDisposition::Available(companion) = envelope.companion
                else {
                    panic!("live aggregate trade lacked a valid typed companion");
                };
                assert_eq!(companion.market_family, FuturesMarketFamily::UsdM);
                assert_eq!(companion.pair.as_str(), "BTCUSDT");
                saw_trade_companion = true;
            }
            saw_reference_price |= matches!(&envelope.event, MarketEvent::ReferencePrice(_));
        }
        saw_spot |= spot.poll().ok().flatten().is_some();
        saw_interest |= interest.poll().ok().flatten().is_some();
        std::thread::sleep(Duration::from_millis(20));
    }
    let public_status = public.status();
    let market_status = market.status();
    let spot_status = spot.status();
    let interest_status = interest.status();
    eprintln!(
        "live_status depth_deltas={depth_deltas} deepest_snapshot={deepest_snapshot} public={public_status:?} market={market_status:?} spot={spot_status:?} interest={interest_status:?}"
    );
    assert!(saw_public_depth, "no Binance Futures public depth event");
    assert!(
        saw_aggressor_trade,
        "no Binance Futures market aggTrade event"
    );
    assert!(saw_trade_companion, "no typed aggregate-trade companion");
    assert!(
        saw_reference_price,
        "no Binance Futures market mark-price event"
    );
    assert!(saw_spot, "no Binance Spot public event");
    assert!(saw_interest, "no sampled open-interest response");
    assert!(started.elapsed() >= Duration::from_secs(19));
    assert!(
        depth_deltas >= 10,
        "insufficient sustained depth continuity"
    );
    assert!(
        deepest_snapshot >= 100,
        "snapshot did not establish deep coverage"
    );
    assert_latency_distribution(public_status.receive_latency);
    assert_latency_distribution(market_status.receive_latency);
    assert_latency_distribution(spot_status.receive_latency);
    assert_latency_distribution(interest_status.request_latency);
}

fn assert_latency_distribution(value: LatencyDistribution) {
    assert!(value.count > 0, "latency distribution has no samples");
    if value.current_us.is_none() {
        assert_eq!(
            value.readiness,
            v2_runtime_core::LatencyReadiness::ClockSkew
        );
        assert!(value.rejected_samples > 0);
    }
    assert!(value.p50_us <= value.p95_us);
    assert!(value.p95_us <= value.p99_us);
    assert!(value.p99_us <= value.max_us);
}
