use super::*;

fn level(price: f64, quantity: f64) -> BookLevel {
    BookLevel { price, quantity }
}

fn exact_level(price: f64, quantity: f64) -> ExactBookLevel {
    InstrumentGrid::decimal_atoms()
        .parse_exact_level(&price.to_string(), &quantity.to_string())
        .unwrap()
}

#[test]
fn reconstructs_one_book_and_exposes_bounded_depth_views() {
    let mut book = LocalOrderBook::new("BTCUSDT", BookDepth::L1);
    assert_eq!(
        book.apply_snapshot(
            10,
            vec![level(101.0, 2.0), level(100.0, 3.0)],
            vec![level(102.0, 1.0), level(103.0, 4.0)],
            1_000,
        ),
        BookApplyOutcome::Applied
    );
    let snapshot = book.snapshot();
    assert_eq!(snapshot.bids.len(), 2);
    assert_eq!(snapshot.asks.len(), 2);
    let view = snapshot.selected_view();
    assert_eq!(view.bids, &[level(101.0, 2.0)]);
    assert_eq!(view.asks, &[level(102.0, 1.0)]);
}

#[test]
fn rejects_gaps_and_marks_book_unavailable() {
    let mut book = LocalOrderBook::new("BTCUSDT", BookDepth::L5);
    book.apply_snapshot(10, vec![level(100.0, 1.0)], vec![level(101.0, 1.0)], 1_000);
    let outcome = book.apply_delta(&DepthDelta {
        symbol: "BTCUSDT".to_owned(),
        first_update_id: 12,
        final_update_id: 12,
        previous_final_update_id: Some(10),
        source_generation: 1,
        grid: InstrumentGrid::decimal_atoms(),
        bids: vec![],
        asks: vec![],
        exchange_time_us: 1_100,
        received_time_us: 1_101,
    });
    assert_eq!(outcome, BookApplyOutcome::GapDetected);
    assert_eq!(book.validity(), BookValidity::GapDetected);
    assert_eq!(book.snapshot().gap_count, 1);
}

#[test]
fn ignores_stale_delta_without_mutating_book() {
    let mut book = LocalOrderBook::new("BTCUSDT", BookDepth::L5);
    book.apply_snapshot(10, vec![level(100.0, 1.0)], vec![level(101.0, 1.0)], 1_000);
    let before = book.snapshot();
    let outcome = book.apply_delta(&DepthDelta {
        symbol: "BTCUSDT".to_owned(),
        first_update_id: 9,
        final_update_id: 9,
        previous_final_update_id: Some(8),
        source_generation: 1,
        grid: InstrumentGrid::decimal_atoms(),
        bids: vec![exact_level(100.0, 99.0)],
        asks: vec![],
        exchange_time_us: 900,
        received_time_us: 901,
    });
    assert_eq!(outcome, BookApplyOutcome::Stale);
    assert_eq!(book.snapshot(), before);
}

#[test]
fn duplicate_delta_is_stale_and_cannot_mutate_the_book_twice() {
    let grid = InstrumentGrid::decimal_atoms();
    let mut book = LocalOrderBook::new("BTCUSDT", BookDepth::L5);
    book.apply_snapshot(10, vec![level(100.0, 1.0)], vec![level(101.0, 1.0)], 1_000);
    let delta = DepthDelta {
        symbol: "BTCUSDT".to_owned(),
        first_update_id: 10,
        final_update_id: 11,
        previous_final_update_id: Some(10),
        source_generation: 1,
        grid,
        bids: vec![grid.parse_exact_level("100", "2").unwrap()],
        asks: vec![],
        exchange_time_us: 1_100,
        received_time_us: 1_101,
    };
    assert_eq!(book.apply_delta(&delta), BookApplyOutcome::Applied);
    let accepted = book.snapshot();
    assert_eq!(book.apply_delta(&delta), BookApplyOutcome::Stale);
    assert_eq!(book.snapshot(), accepted);
}

#[test]
fn stale_transition_is_explicit() {
    let mut book = LocalOrderBook::new("BTCUSDT", BookDepth::L5);
    book.apply_snapshot(10, vec![level(100.0, 1.0)], vec![level(101.0, 1.0)], 1_000);
    book.mark_stale();
    assert_eq!(book.validity(), BookValidity::Stale);
}

#[test]
fn reconfigured_market_rejects_late_events_from_the_previous_symbol() {
    let mut market = MarketRuntime::new("BTCUSDT", BookDepth::L5);
    market.reconfigure("ETHUSDT", BookDepth::L20);
    let outcome = market.apply(&MarketEvent::DepthSnapshot(DepthSnapshot {
        symbol: "BTCUSDT".to_owned(),
        last_update_id: 10,
        source_generation: 1,
        grid: InstrumentGrid::decimal_atoms(),
        bids: vec![exact_level(100.0, 1.0)],
        asks: vec![exact_level(101.0, 1.0)],
        exchange_time_us: 1_000,
        received_time_us: 1_100,
    }));
    assert_eq!(outcome, MarketApplyOutcome::Unavailable);
    assert_eq!(market.snapshot().symbol, "ETHUSDT");
    assert_eq!(market.snapshot().validity, BookValidity::Unavailable);
    assert!(market.snapshot().bids.is_empty());
    assert_eq!(market.last_event_us(), 0);
}

#[test]
fn l20_view_retains_l1000_and_promotes_the_twenty_first_level() {
    let mut book = LocalOrderBook::new("BTCUSDT", BookDepth::L20);
    let bids = (0..1_000)
        .map(|offset| level(10_000.0 - offset as f64, 1.0))
        .collect::<Vec<_>>();
    let asks = (0..1_000)
        .map(|offset| level(10_001.0 + offset as f64, 1.0))
        .collect::<Vec<_>>();
    assert_eq!(
        book.apply_snapshot(10, bids, asks, 1_000),
        BookApplyOutcome::Applied
    );
    let before = book.snapshot();
    assert_eq!(before.retained_bid_levels, 1_000);
    assert_eq!(before.retained_ask_levels, 1_000);
    assert_eq!(before.selected_view().bids.len(), 20);
    let promoted = before.bids[20];

    assert_eq!(
        book.apply_delta(&DepthDelta {
            symbol: "BTCUSDT".to_owned(),
            first_update_id: 10,
            final_update_id: 11,
            previous_final_update_id: Some(10),
            source_generation: 1,
            grid: InstrumentGrid::decimal_atoms(),
            bids: vec![exact_level(10_000.0, 0.0)],
            asks: vec![],
            exchange_time_us: 1_100,
            received_time_us: 1_101,
        }),
        BookApplyOutcome::Applied
    );
    let after = book.snapshot();
    assert_eq!(after.selected_view().bids[19], promoted);
    assert_eq!(after.retained_bid_levels, 999);
    assert_eq!(
        after.rank_view(BookDepth::L5).sequence,
        after.rank_view(BookDepth::L1000).sequence
    );
    assert_eq!(
        after.rank_view(BookDepth::L5).checksum,
        after.rank_view(BookDepth::L1000).checksum
    );
    let rank = after.rank_view(BookDepth::L20);
    assert!(rank.bid_quote_depth > 0.0);
    assert!(rank.ask_quote_depth > 0.0);
    assert!(rank.bid_max_distance_bps > 0.0);
    let distance = after.distance_view(25);
    assert_eq!(distance.sequence, rank.sequence);
    assert_eq!(distance.checksum, rank.checksum);
    assert!(distance.bid_coverage_bps > 0);
    assert!(distance.ask_coverage_bps > 0);
}

#[test]
fn previous_sequence_mismatch_invalidates_generation_and_late_generation_cannot_mutate() {
    let grid = InstrumentGrid::decimal_atoms();
    let mut book = LocalOrderBook::new("BTCUSDT", BookDepth::L20);
    assert_eq!(
        book.apply_snapshot_event(&DepthSnapshot {
            symbol: "BTCUSDT".to_owned(),
            last_update_id: 100,
            source_generation: 2,
            grid,
            bids: vec![exact_level(100.0, 1.0)],
            asks: vec![exact_level(101.0, 1.0)],
            exchange_time_us: 1_000,
            received_time_us: 1_001,
        }),
        BookApplyOutcome::Applied
    );
    let late = DepthDelta {
        symbol: "BTCUSDT".to_owned(),
        first_update_id: 101,
        final_update_id: 101,
        previous_final_update_id: Some(100),
        source_generation: 1,
        grid,
        bids: vec![exact_level(100.0, 9.0)],
        asks: vec![],
        exchange_time_us: 1_100,
        received_time_us: 1_101,
    };
    assert_eq!(book.apply_delta(&late), BookApplyOutcome::Unavailable);
    assert_eq!(book.snapshot().bids[0].quantity, 1.0);

    let mut broken = late;
    broken.source_generation = 2;
    broken.previous_final_update_id = Some(99);
    assert_eq!(book.apply_delta(&broken), BookApplyOutcome::GapDetected);
    assert_eq!(book.validity(), BookValidity::GapDetected);
}

#[test]
fn explicit_source_loss_requires_a_new_generation_snapshot() {
    let grid = InstrumentGrid::decimal_atoms();
    let mut market = MarketRuntime::new("BTCUSDT", BookDepth::L20);
    let snapshot = DepthSnapshot {
        symbol: "BTCUSDT".to_owned(),
        last_update_id: 100,
        source_generation: 7,
        grid,
        bids: vec![exact_level(100.0, 1.0)],
        asks: vec![exact_level(101.0, 1.0)],
        exchange_time_us: 1_000,
        received_time_us: 1_001,
    };
    assert_eq!(
        market.apply(&MarketEvent::DepthSnapshot(snapshot.clone())),
        MarketApplyOutcome::Accepted
    );

    assert!(market.invalidate_depth_source("depth admission queue full"));
    let invalid = market.snapshot();
    assert_eq!(invalid.validity, BookValidity::GapDetected);
    assert_eq!(invalid.source_generation, 7);
    assert_eq!(invalid.last_update_id, 100);

    let mut delayed = snapshot;
    delayed.last_update_id = 200;
    delayed.bids = vec![exact_level(100.0, 9.0)];
    assert_eq!(
        market.apply(&MarketEvent::DepthSnapshot(delayed)),
        MarketApplyOutcome::Unavailable
    );
    assert_eq!(market.snapshot().bids[0].quantity, 1.0);

    let recovered = DepthSnapshot {
        symbol: "BTCUSDT".to_owned(),
        last_update_id: 300,
        source_generation: 8,
        grid,
        bids: vec![exact_level(100.0, 2.0)],
        asks: vec![exact_level(101.0, 2.0)],
        exchange_time_us: 2_000,
        received_time_us: 2_001,
    };
    assert_eq!(
        market.apply(&MarketEvent::DepthSnapshot(recovered)),
        MarketApplyOutcome::Accepted
    );
    let recovered = market.snapshot();
    assert_eq!(recovered.validity, BookValidity::Valid);
    assert_eq!(recovered.source_generation, 8);
    assert_eq!(recovered.last_update_id, 300);
    assert_eq!(recovered.bids[0].quantity, 2.0);
}

#[test]
fn first_delta_bridges_snapshot_by_u_range_then_uses_pu() {
    let grid = InstrumentGrid::decimal_atoms();
    let mut book = LocalOrderBook::new("BTCUSDT", BookDepth::L20);
    book.apply_snapshot_event(&DepthSnapshot {
        symbol: "BTCUSDT".to_owned(),
        last_update_id: 100,
        source_generation: 4,
        grid,
        bids: vec![exact_level(100.0, 1.0)],
        asks: vec![exact_level(101.0, 1.0)],
        exchange_time_us: 1_000,
        received_time_us: 1_001,
    });
    assert_eq!(
        book.apply_delta(&DepthDelta {
            symbol: "BTCUSDT".to_owned(),
            first_update_id: 99,
            final_update_id: 101,
            previous_final_update_id: Some(97),
            source_generation: 4,
            grid,
            bids: vec![exact_level(100.0, 2.0)],
            asks: vec![],
            exchange_time_us: 1_100,
            received_time_us: 1_101,
        }),
        BookApplyOutcome::Applied
    );
    assert_eq!(
        book.apply_delta(&DepthDelta {
            symbol: "BTCUSDT".to_owned(),
            first_update_id: 102,
            final_update_id: 103,
            previous_final_update_id: Some(101),
            source_generation: 4,
            grid,
            bids: vec![],
            asks: vec![],
            exchange_time_us: 1_200,
            received_time_us: 1_201,
        }),
        BookApplyOutcome::Applied
    );
}

#[test]
fn crossed_delta_rolls_back_exact_mutation_before_invalidating() {
    let mut book = LocalOrderBook::new("BTCUSDT", BookDepth::L20);
    book.apply_snapshot(10, vec![level(100.0, 1.0)], vec![level(101.0, 1.0)], 1_000);
    let before = book.snapshot();
    let outcome = book.apply_delta(&DepthDelta {
        symbol: "BTCUSDT".to_owned(),
        first_update_id: 10,
        final_update_id: 11,
        previous_final_update_id: Some(9),
        source_generation: 1,
        grid: InstrumentGrid::decimal_atoms(),
        bids: vec![],
        asks: vec![exact_level(99.0, 1.0)],
        exchange_time_us: 1_100,
        received_time_us: 1_101,
    });
    assert_eq!(outcome, BookApplyOutcome::Unavailable);
    let after = book.snapshot();
    assert_eq!(after.bids, before.bids);
    assert_eq!(after.asks, before.asks);
    assert_eq!(after.validity, BookValidity::Unavailable);
}

#[test]
fn bounded_l1000_burst_reports_update_cost_without_growth() {
    let mut book = LocalOrderBook::new("BTCUSDT", BookDepth::L20);
    let bids = (0..1_000)
        .map(|offset| level(10_000.0 - offset as f64, 1.0))
        .collect();
    let asks = (0..1_000)
        .map(|offset| level(10_001.0 + offset as f64, 1.0))
        .collect();
    book.apply_snapshot(100, bids, asks, 1_000);
    let started = std::time::Instant::now();
    for index in 0..10_000_u64 {
        let final_update_id = 101 + index;
        let outcome = book.apply_delta(&DepthDelta {
            symbol: "BTCUSDT".to_owned(),
            first_update_id: if index == 0 { 100 } else { final_update_id },
            final_update_id,
            previous_final_update_id: Some(final_update_id.saturating_sub(1)),
            source_generation: 1,
            grid: InstrumentGrid::decimal_atoms(),
            bids: vec![exact_level(10_000.0, 1.0 + (index % 10) as f64)],
            asks: vec![],
            exchange_time_us: 1_001 + index,
            received_time_us: 1_001 + index,
        });
        assert_eq!(outcome, BookApplyOutcome::Applied);
    }
    let elapsed = started.elapsed();
    let snapshot = book.snapshot();
    assert_eq!(snapshot.retained_bid_levels, 1_000);
    assert_eq!(snapshot.retained_ask_levels, 1_000);
    eprintln!(
        "integrity_benchmark updates=10000 elapsed_us={} ns_per_update={}",
        elapsed.as_micros(),
        elapsed.as_nanos() / 10_000
    );
}
