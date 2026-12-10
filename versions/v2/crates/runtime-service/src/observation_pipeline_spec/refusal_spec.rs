use super::*;

#[test]
fn all_readable_entrypoints_account_foreign_settings_without_accepting_a_fact() {
    let mut c = SettingsCandidate::minimal("BTCUSDT");
    c.dataset_policy.enabled = false;
    c.observation_policy.companion_recording_enabled = false;
    c.observation_policy.executed_trade_bridge = true;
    c.observation_policy.reference_price_bridge = true;
    c.observation_policy.current_open_interest_bridge = true;
    c.observation_policy.forced_liquidation_bridge = true;
    let a = SettingsPort::new().apply(c.clone()).unwrap();
    c.leverage = 2.0;
    let b = SettingsPort::new().apply(c).unwrap();
    let pipeline = ObservationPipeline::new();
    apply_settings_with_retry(&pipeline, &a);
    let rich = rich_companion(&b, 3, 91, 2005, 2.0, Some(1.0));
    assert_eq!(
        pipeline.try_publish_accepted_with_companion(
            &canonical_trade_matching(&b, &rich),
            Some(AggregateTradeCompanionDisposition::Available(rich)),
            &b
        ),
        IngressOutcome::Unavailable
    );
    assert_eq!(
        pipeline.try_publish_direct(direct_trade(&b, 8, 92, 2005), &b),
        IngressOutcome::Unavailable
    );

    let parse = |payload| {
        parse_event_with_companion(
            payload,
            2005,
            &AdapterConfig::btcusdt_market(),
            7,
            v2_runtime_core::InstrumentGrid::decimal_atoms(),
            &SourceProvenanceAuthority::new(b.revision(), b.fingerprint()),
        )
        .unwrap()
        .unwrap()
    };
    let mark = parse(
        r#"{"e":"markPriceUpdate","E":2,"s":"BTCUSDT","p":"100","i":"99","r":"0.001","T":3}"#,
    );
    assert_eq!(
        pipeline.try_publish_accepted_mark(&mark.event, mark.mark, mark.source_time, &b),
        IngressOutcome::Unavailable
    );
    let liquidation = parse(
        r#"{"e":"forceOrder","E":2,"o":{"s":"BTCUSDT","S":"SELL","p":"100","q":"3","z":"1","l":"0.25","ap":"98.5","X":"PARTIALLY_FILLED","T":1}}"#,
    );
    assert_eq!(
        pipeline.try_publish_accepted_liquidation(
            &liquidation.event,
            liquidation.liquidation.unwrap(),
            &b
        ),
        IngressOutcome::Unavailable
    );
    let producer =
        crate::market_worker_open_interest::slot::start_source(b.clone(), || Ok(()), || Some(9))
            .unwrap()
            .unwrap();
    let oi = v2_market_data_binance::source_time::parse_open_interest_with_time(
        r#"{"symbol":"BTCUSDT","openInterest":"100","time":2}"#,
        2005,
        93,
        b.candidate().open_interest_poll_us,
        None,
        b.revision(),
        b.fingerprint(),
        false,
    )
    .unwrap();
    let captured = producer.capture_with_time(oi).unwrap();
    let time = captured.time_evidence();
    let (event, source) = captured.into_parts();
    // The compatibility event has no producer generation; only the typed port
    // below can retain an exact OI loss. Borrowing the active epoch would add two.
    assert_eq!(
        pipeline.try_publish_accepted_with_companion(&event, None, &b),
        IngressOutcome::Unavailable
    );
    assert_eq!(
        pipeline.try_publish_accepted_open_interest(&event, source, time, &b),
        IngressOutcome::Unavailable
    );

    let deadline = Instant::now() + Duration::from_secs(1);
    loop {
        let Some(snapshot) = pipeline.snapshot() else {
            assert!(
                Instant::now() < deadline,
                "initial publication did not arrive"
            );
            std::thread::yield_now();
            continue;
        };
        let expected = [
            (ObservationFamily::ExecutedTrade, 2),
            (ObservationFamily::ReferencePrice, 1),
            (ObservationFamily::CurrentOpenInterest, 1),
            (ObservationFamily::ForcedLiquidation, 1),
        ];
        if expected.iter().all(|(id, count)| {
            snapshot
                .families
                .iter()
                .any(|f| f.family == *id && f.lost == *count)
        }) {
            let Some(lineage) = pipeline.refusal_lineage_for_test() else {
                assert!(
                    Instant::now() < deadline,
                    "negative lineage read remained busy"
                );
                continue;
            };
            if lineage.len() != 5 {
                assert!(Instant::now() < deadline, "exact negative lineage missing");
                continue;
            }
            let expected_tuples = [
                (
                    ObservationFamily::ExecutedTrade,
                    3,
                    91,
                    SourceRoute::FuturesPublicTrade,
                    IdentityProvenance::PayloadVerified,
                ),
                (
                    ObservationFamily::ExecutedTrade,
                    8,
                    92,
                    SourceRoute::FuturesPublicTrade,
                    IdentityProvenance::PayloadVerified,
                ),
                (
                    ObservationFamily::ReferencePrice,
                    7,
                    2,
                    SourceRoute::MarkPrice,
                    IdentityProvenance::CompatibilityRoute,
                ),
                (
                    ObservationFamily::CurrentOpenInterest,
                    9,
                    93,
                    SourceRoute::CurrentOpenInterest,
                    IdentityProvenance::CompatibilityRoute,
                ),
                (
                    ObservationFamily::ForcedLiquidation,
                    7,
                    0,
                    SourceRoute::ForcedLiquidation,
                    IdentityProvenance::RouteConfigured,
                ),
            ];
            for (family, generation, sequence, route, provenance) in expected_tuples {
                let (loss, scope, unbound) = lineage
                    .iter()
                    .find(|(v, _, _)| {
                        v.family == family
                            && v.source_generation == generation
                            && v.provider_sequence == sequence
                    })
                    .expect("each entrypoint retains its exact original tuple");
                assert_eq!((loss.event_time_us, loss.receive_time_us), (2000, 2005));
                let source = scope
                    .expect("original source must remain identifiable")
                    .source;
                assert_eq!(
                    (source.settings_revision, source.settings_fingerprint),
                    (b.revision(), b.fingerprint())
                );
                assert_eq!(
                    (source.market_family, source.route, source.provenance),
                    (MarketFamily::UsdM, route, provenance)
                );
                assert_eq!(source.pair.as_str(), b.pair().as_str());
                assert_eq!(source.source_generation, generation);
                assert!(*unbound, "a foreign refusal acquired captureA");
            }
            for (id, _) in expected {
                let f = snapshot.families.iter().find(|f| f.family == id).unwrap();
                assert_eq!(
                    (f.observed, f.last_sequence, f.last_receive_time_us),
                    (0, 0, 0)
                );
                assert!(f.limitations.contains(&LimitationCode::AdmissionLoss));
            }
            assert!(
                snapshot
                    .families
                    .iter()
                    .filter(|f| !expected.iter().any(|(id, _)| *id == f.family))
                    .all(|f| f.lost == 0)
            );
            assert_eq!(
                (snapshot.settings_revision, snapshot.settings_fingerprint),
                (a.revision(), a.fingerprint())
            );
            break;
        }
        assert!(
            Instant::now() < deadline,
            "five negative entrypoints did not converge"
        );
        std::thread::yield_now();
    }
}
