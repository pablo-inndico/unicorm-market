#[path = "../../../fixtures/baseline-input.rs"]
mod baseline_common;
use baseline_common::*;
use std::{sync::Arc, time::Instant};
use v2_analysis_contracts::*;
use v2_market_analysis::*;
use v2_runtime_core::*;
#[test]
fn real_native_owners_feed_the_selector_without_recalculation_or_settings_copies() {
    let began = Instant::now();
    let (mut input, mut read) = fixture();
    let s = input.settings.clone();
    let p = s.operation_profile().policy;
    let mut context = ContextAggregator::from_settings(Some(s.clone()));
    let mut flow = ExecutedFlowCalculator::new(p.fast_window_us, 4096);
    let mut liquidity = LiquidityDynamicsCalculator::with_window(2, p.fast_window_us);
    let mut book = LocalOrderBook::new("BTCUSDT", BookDepth::L5);
    let start = NOW - p.slow_window_us;
    let steps = p.slow_window_us / p.decision_cadence_us;
    book.apply_snapshot(
        1,
        vec![
            BookLevel {
                price: 9995.,
                quantity: 2.,
            },
            BookLevel {
                price: 9900.,
                quantity: 1.,
            },
        ],
        vec![
            BookLevel {
                price: 10005.,
                quantity: 1.,
            },
            BookLevel {
                price: 10100.,
                quantity: 1.,
            },
        ],
        start,
    );
    for k in 0..=steps {
        let at = start + k * p.decision_cadence_us;
        if k > 0 {
            let m = book.snapshot();
            assert_eq!(
                book.apply_delta(&DepthDelta {
                    symbol: "BTCUSDT".into(),
                    first_update_id: if k == 1 { 1 } else { k + 1 },
                    final_update_id: k + 1,
                    previous_final_update_id: Some(k),
                    source_generation: m.source_generation,
                    grid: m.grid,
                    bids: vec![
                        m.grid
                            .parse_exact_level("9995", if k % 2 == 0 { "2" } else { "3" })
                            .unwrap()
                    ],
                    asks: vec![],
                    exchange_time_us: at,
                    received_time_us: at
                }),
                BookApplyOutcome::Applied
            );
        }
        let m = book.snapshot();
        assert_eq!(
            m.source_generation, 1,
            "fixture observes one actual source epoch throughout its retained windows"
        );
        context.sample_at(at, &m, None);
        flow.observe(&AggressorTradeEvent {
            source: SourceIdentity {
                venue: SourceVenue::FuturesPerpetual,
                instrument: "BTCUSDT".into(),
                sequence: k + 1,
                event_time_us: at,
                receive_time_us: at,
                source_revision: s.revision(),
                source_fingerprint: s.fingerprint(),
            },
            side: if k % 2 == 0 {
                AggressorSide::Buy
            } else {
                AggressorSide::Sell
            },
            price: 10000.,
            quantity: 1.,
        });
        liquidity.observe(&m, at, at, s.revision(), s.fingerprint());
    }
    let view = Arc::make_mut(&mut input);
    let cp = view.context.as_mut().unwrap();
    cp.snapshot = Arc::new(context.snapshot());
    cp.region = Some(BookRegion {
        bid_levels: 2,
        ask_levels: 2,
        farthest_bid: 9900.,
        farthest_ask: 10100.,
    });
    let e = view.evidence.as_mut().unwrap();
    let ep = Arc::make_mut(&mut e.snapshot);
    ep.revision = steps + 1;
    ep.executed_flow = flow.snapshot(NOW, s.candidate().futures_freshness_us);
    ep.liquidity = liquidity.snapshot(NOW, s.candidate().futures_freshness_us);
    for (owner, source, route) in [
        (
            InputOwner::Context,
            cp.source.as_mut().unwrap(),
            "canonical-context",
        ),
        (
            InputOwner::ExecutedFlow,
            &mut e.executed.as_mut().unwrap().current,
            ep.executed_flow.source.as_str(),
        ),
        (
            InputOwner::Liquidity,
            &mut e.liquidity.as_mut().unwrap().current,
            ep.liquidity.source.as_str(),
        ),
    ] {
        let stamp = Arc::make_mut(source);
        stamp.current.sequence = steps + 1;
        stamp.current.route = route.into();
        stamp.publication_revision = steps + 1;
        *read.sources.iter_mut().find(|v| v.owner == owner).unwrap() = stamp.current.clone();
    }
    let pair = e.liquidity.as_mut().unwrap();
    pair.region = cp.region;
    let previous = Arc::make_mut(pair.previous.as_mut().unwrap());
    previous.current.route = pair.current.current.route.clone();
    previous.current.sequence = steps;
    previous.event_at_us = NOW - p.decision_cadence_us;
    previous.received_at_us = previous.event_at_us;
    previous.calculated_at_us = previous.event_at_us;
    previous.published_at_us = previous.event_at_us;
    previous.publication_revision = steps;
    let before = input.evidence.as_ref().unwrap().snapshot.clone();
    let selected = admit_analysis_inputs(input.clone(), &read).unwrap();
    let v = select_baseline_features(selected, &FeatureSchema::c1(), &read).unwrap();
    assert_eq!(
        v.values[0],
        input
            .context
            .as_ref()
            .unwrap()
            .snapshot
            .fast
            .spread_bps
            .unwrap()
    );
    assert_eq!(
        v.values[4],
        before
            .executed_flow
            .metric("buy_sell_imbalance")
            .unwrap()
            .value
            .unwrap()
    );
    assert_eq!(
        v.values[5],
        before
            .liquidity
            .metric("multi_level_ofi_quote")
            .unwrap()
            .value
            .unwrap()
    );
    assert!(Arc::ptr_eq(
        &before,
        &v.selection.input.evidence.as_ref().unwrap().snapshot
    ));
    assert!(Arc::ptr_eq(&s, &v.selection.input.settings));
    assert!(began.elapsed().as_secs() < 5);
    eprintln!(
        "NATIVE_CONFORMANCE samples={} elapsed_us={} requested_bytes={}",
        steps + 1,
        began.elapsed().as_micros(),
        v.selection.requested_bytes
    );
}
