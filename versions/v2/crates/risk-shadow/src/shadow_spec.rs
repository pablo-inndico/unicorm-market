#![cfg(test)]
use crate::{ClosedTrade, EntryProbe, Store, book_quote, copy_levels};
use std::sync::Arc;
use v2_risk_contracts::TradeSide;
use v2_risk_simulation::{ExitReason, Session, catalogue, reference_terms, run_trade};
use v2_runtime_core::{BookLevel, BookValidity, MarketStateSnapshot};

const T0: u64 = 20_796 * 86_400_000_000;
const S: u64 = 1_000_000;

fn snapshot(bid: f64, ask: f64, validity: BookValidity) -> MarketStateSnapshot {
    let side = |price| -> Arc<[BookLevel]> {
        Arc::from(vec![BookLevel {
            price,
            quantity: 2.0,
        }])
    };
    MarketStateSnapshot {
        validity,
        bids: side(bid),
        asks: side(ask),
        last_receive_time_us: T0,
        ..MarketStateSnapshot::default()
    }
}

#[test]
fn quote_reports_mid_spread_and_age_of_a_valid_book() {
    let quote = book_quote(
        &snapshot(99_999.0, 100_001.0, BookValidity::Valid),
        T0 + 250_000,
    )
    .unwrap();
    assert_eq!((quote.mid, quote.age_us), (100_000.0, 250_000));
    assert!((quote.spread_bps - 0.2).abs() < 1e-12);
}

#[test]
fn quote_is_missing_for_invalid_crossed_or_one_sided_books() {
    for validity in [
        BookValidity::Stale,
        BookValidity::GapDetected,
        BookValidity::Unavailable,
    ] {
        assert_eq!(
            book_quote(&snapshot(99_999.0, 100_001.0, validity), T0),
            None
        );
    }
    assert_eq!(
        book_quote(&snapshot(100_001.0, 99_999.0, BookValidity::Valid), T0),
        None
    );
    assert_eq!(
        book_quote(&snapshot(100_000.0, 100_000.0, BookValidity::Valid), T0),
        None
    );
    let mut empty = snapshot(99_999.0, 100_001.0, BookValidity::Valid);
    empty.asks = Arc::from(Vec::new());
    assert_eq!(book_quote(&empty, T0), None);
}

#[test]
fn levels_are_copied_best_first_into_a_reused_buffer() {
    let mut buffer = Vec::with_capacity(4);
    copy_levels(&snapshot(1.0, 2.0, BookValidity::Valid).bids, &mut buffer);
    copy_levels(&snapshot(3.0, 4.0, BookValidity::Valid).asks, &mut buffer);
    assert_eq!(
        (buffer.len(), buffer[0].price, buffer[0].quantity),
        (1, 4.0, 2.0)
    );
}

#[test]
fn probe_alternates_sides_and_waits_for_rearm_plus_cooldown() {
    let mut probe = EntryProbe::new(30 * S, T0 + 5 * S);
    assert_eq!(probe.poll(T0), None, "not before the first attempt time");
    assert_eq!(probe.poll(T0 + 5 * S), Some(TradeSide::Long));
    assert_eq!(
        probe.poll(T0 + 500 * S),
        None,
        "disarmed while a position is open"
    );
    probe.rearm(T0 + 600 * S);
    assert_eq!(probe.poll(T0 + 629 * S), None);
    assert_eq!(probe.poll(T0 + 630 * S), Some(TradeSide::Short));
    probe.rearm(T0 + 700 * S);
    assert_eq!(probe.poll(T0 + 730 * S), Some(TradeSide::Long));
}

#[test]
fn store_persists_trades_and_rebuilds_the_closed_history() {
    let mut store = Store::in_memory().unwrap();
    store.start_run(T0, "BTCUSDT", "spec").unwrap();
    let mut session = Session::new(reference_terms(), T0);
    let scenarios = catalogue();
    let figures = v2_execution_economics::compute_figures(&reference_terms(), &Zero).unwrap();
    for name in ["target", "stop", "timeout"] {
        let scenario = scenarios.iter().find(|s| s.name == name).unwrap();
        let report = run_trade(&mut session, scenario).unwrap();
        store.record_trade(&report, &figures, "None").unwrap();
    }
    store.record_event(T0, "veto", "DailyBreaker").unwrap();
    let summary = store.summary().unwrap();
    assert_eq!((summary.trades, summary.targets, summary.stops), (3, 1, 1));
    assert!((summary.net_quote - (7.7982 - 6.8991 - 0.3024)).abs() < 1e-3);
    assert_eq!(summary.cost_divergences, 0);
    let closed = store.closed_trades_since(T0).unwrap();
    assert_eq!(closed.len(), 3);
    assert!(
        closed
            .windows(2)
            .all(|pair| pair[0].closed_at_us <= pair[1].closed_at_us)
    );
    assert_eq!(closed.iter().filter(|trade| trade.by_stop).count(), 1);
    let later = store.closed_trades_since(closed[1].closed_at_us).unwrap();
    assert_eq!(later.len(), 2, "the bound is inclusive");
    let _: ClosedTrade = later[0];
    assert_eq!(
        format!("{:?}", ExitReason::Target),
        "Target",
        "stored text is the stable name"
    );
}

#[test]
fn store_keeps_cost_breakdown_liquidity_and_the_blocking_rule() {
    let mut store = Store::in_memory().unwrap();
    store.start_run(T0, "BTCUSDT", "spec").unwrap();
    let mut session = Session::new(reference_terms(), T0);
    let figures = v2_execution_economics::compute_figures(&reference_terms(), &Zero).unwrap();
    let scenarios = catalogue();
    let stop = scenarios.iter().find(|s| s.name == "stop").unwrap();
    for _ in 0..3 {
        store
            .record_trade(&run_trade(&mut session, stop).unwrap(), &figures, "None")
            .unwrap();
    }
    let vetoed = run_trade(&mut session, stop).unwrap();
    assert_eq!(vetoed.exit, ExitReason::NotOpened);
    store.record_veto(&vetoed).unwrap();
    let row: (String, String, f64, f64, f64, f64, f64) = store
        .connection()
        .query_row(
            "SELECT entry_liquidity, exit_liquidity, entry_fee_quote, exit_fee_quote,
               half_spread_quote, impact_quote, cost_quote FROM shadow_trade LIMIT 1",
            [],
            |r| {
                Ok((
                    r.get(0)?,
                    r.get(1)?,
                    r.get(2)?,
                    r.get(3)?,
                    r.get(4)?,
                    r.get(5)?,
                    r.get(6)?,
                ))
            },
        )
        .unwrap();
    assert_eq!((row.0.as_str(), row.1.as_str()), ("Maker", "Taker"));
    assert!((row.2 + row.3 + row.4 + row.5 - row.6).abs() < 1e-9);
    assert!((row.2 - 0.6).abs() < 1e-9, "maker 2 bps on 3,000");
    let detail: String = store
        .connection()
        .query_row(
            "SELECT detail FROM shadow_event WHERE kind = 'veto'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(detail, "Long DailyBreaker Veto { reason: DailyStopCount }");
}

#[test]
fn store_upgrades_a_file_written_before_the_cost_columns_existed() {
    let connection = rusqlite::Connection::open_in_memory().unwrap();
    connection.execute_batch(crate::store::SCHEMA_V1).unwrap();
    let store = Store::prepare(connection).unwrap();
    let columns: i64 = store
        .connection()
        .query_row(
            "SELECT COUNT(*) FROM pragma_table_info('shadow_trade') WHERE name IN
               ('entry_liquidity','exit_liquidity','entry_fee_quote','exit_fee_quote',
                'half_spread_quote','impact_quote','entry_notional_quote','margin_used_quote',
                'maker_fee_bps','taker_fee_bps','counterfactual','injected_fault','blocked_by',
                'target_distance_bps','stop_distance_bps')",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(columns, 15);
    assert!(Store::prepare(rusqlite::Connection::open_in_memory().unwrap()).is_ok());
}

#[test]
fn counterfactual_trades_are_stored_flagged_and_never_rebuild_the_limits() {
    let mut store = Store::in_memory().unwrap();
    store.start_run(T0, "BTCUSDT", "spec").unwrap();
    let mut session = Session::new(reference_terms(), T0);
    session.measure_breakers = true;
    let figures = v2_execution_economics::compute_figures(&reference_terms(), &Zero).unwrap();
    let scenarios = catalogue();
    let stop = scenarios.iter().find(|s| s.name == "stop").unwrap();
    for _ in 0..5 {
        let report = run_trade(&mut session, stop).unwrap();
        store.record_trade(&report, &figures, "RejectStop").unwrap();
    }
    assert_eq!(
        store.closed_trades_since(T0).unwrap().len(),
        3,
        "only what Risk allowed"
    );
    let (flagged, fault, rule, stop_bps): (i64, String, String, f64) = store
        .connection()
        .query_row(
            "SELECT SUM(counterfactual), MAX(injected_fault), MAX(blocked_by),
               MAX(stop_distance_bps) FROM shadow_trade",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .unwrap();
    assert_eq!((flagged, fault.as_str()), (2, "RejectStop"));
    assert_eq!(rule, "DailyBreaker Veto { reason: DailyStopCount }");
    assert!((stop_bps - 16.0).abs() < 1e-9);
}

#[test]
fn empty_store_summarises_to_zero() {
    assert_eq!(
        Store::in_memory().unwrap().summary().unwrap(),
        crate::Summary::default()
    );
}

struct Zero;
impl v2_risk_contracts::ImpactSource for Zero {
    fn taker_impact(
        &self,
        _query: v2_risk_contracts::ImpactQuery,
    ) -> v2_risk_contracts::DepthImpact {
        v2_risk_contracts::DepthImpact::Available { quote: 0.0 }
    }
}
