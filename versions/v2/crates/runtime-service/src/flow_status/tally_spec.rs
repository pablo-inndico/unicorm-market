//! The decision path leaves its counts without ever waiting for a reader.
use v2_entry_flow::{Direction, FlowRecord, Instant, LedgerStart, Resumption};
use v2_execution_store::FlowMessage;
use v2_runtime_core::{BookLevel, MarketStateSnapshot};

use super::*;
use crate::direction_owner::spec::{T0, market, operation};
use crate::entry_flow_host::FlowHost;
use crate::entry_flow_host::spec::stopped;

/// Measuring over the shadow port, with a target of five times the cost
/// so that the quiet market of these specs is offered to Risk.
const BOTH: &str =
    "direction.mode = measure\nexecution.mode = shadow\nbarriers.target_cost_multiple = 5";

/// The records of a chain fed 700 quiet seconds in which the fusion
/// always says up.
fn records() -> Vec<FlowRecord> {
    let ledger = LedgerStart::fresh();
    let (mut host, reader) = FlowHost::start(operation(BOTH), T0, None, &ledger)
        .unwrap()
        .unwrap();
    for second in 0..700 {
        let level = |price, quantity| BookLevel { price, quantity };
        let deep = MarketStateSnapshot {
            bids: vec![level(99.999, 5_000.0)].into(),
            asks: vec![level(100.001, 5_000.0)].into(),
            ..market(second * 1_000_000)
        };
        host.observe(&deep);
        let instant = Instant {
            at_us: T0 + second * 1_000_000,
            side: Some(Direction::Up),
            ceiling_bps: None,
            floor_bps: None,
            channel: None,
            strength: 0.0,
            settings_fingerprint: 0,
            push: None,
            continues: None,
            picture: v2_direction_host::Picture::default(),
            thesis: None,
        };
        host.decide(&instant, &deep);
    }
    let mut records = Vec::new();
    while let Ok(FlowMessage::Record(record)) = reader.messages.try_recv() {
        records.push(record);
    }
    records
}

#[test]
fn every_record_of_the_chain_is_counted_by_verdict_rule_and_result() {
    let tally = StatusTally::default();
    assert_eq!(tally.read().last_call, "none");
    assert_eq!(
        (tally.read().first_event_us, tally.read().last_event_us),
        (None, None)
    );
    for record in records() {
        tally.record(&record);
    }
    let report = stopped(&operation(BOTH), T0);
    tally.record(&FlowRecord::Trade(Box::new(report)));
    let gap = Resumption {
        at_us: T0 + 9,
        last_seen_us: T0,
        blind_us: 9,
    };
    tally.record(&FlowRecord::Resumed(gap));
    (tally.event(T0 + 5), tally.event(T0 + 8));
    (tally.call("warming_up_thesis"), tally.position(true));
    let read = tally.read();
    assert_eq!(
        (read.first_event_us, read.last_event_us),
        (Some(T0 + 5), Some(T0 + 8))
    );
    assert_eq!(
        (read.last_call, read.open_position, read.uncounted),
        ("warming_up_thesis", true, 0)
    );
    let flow = read.flow;
    assert_eq!(flow.candidates, 36);
    assert_eq!(flow.verdicts.values().sum::<u64>(), 36);
    let vetoed = flow.verdicts["vetoed"];
    assert!(vetoed > 0 && flow.verdicts["observed"] > 0 && flow.verdicts["no_barriers"] > 0);
    // Each of them was vetoed by one rule, on its utility.
    assert_eq!(flow.vetoes_by_rule.len(), 1);
    assert_eq!(flow.vetoes_by_rule.values().sum::<u64>(), vetoed);
    assert_eq!((flow.closed_trades, flow.resumed), (1, 1));
    assert_eq!(
        (flow.net_quote, flow.gross_quote),
        (report.net_quote, report.gross_quote)
    );
    assert_eq!(flow.net_bps, report.net_bps);
    // Stopped twenty basis points under the entry, before any cost.
    assert!((flow.gross_bps + 20.0).abs() < 1e-6, "{}", flow.gross_bps);
    assert!(flow.net_bps < flow.gross_bps);
}

#[test]
fn a_tally_that_is_being_read_costs_a_count_and_never_time() {
    let tally = StatusTally::default();
    let gap = FlowRecord::Resumed(Resumption {
        at_us: T0,
        last_seen_us: T0,
        blind_us: 0,
    });
    let held = tally.held();
    tally.record(&gap);
    tally.record(&gap);
    drop(held);
    tally.record(&gap);
    let read = tally.read();
    assert_eq!((read.flow.resumed, read.uncounted), (1, 2));
    // A word the tally does not know reads as no call.
    tally.call("something else");
    assert_eq!(tally.read().last_call, "none");
}

#[test]
fn the_reason_of_the_last_no_trade_outlives_the_sided_measurements_after_it() {
    use crate::flow_status::LiveView;
    let view = |no_trade: Option<&str>| LiveView {
        row: v2_direction_host::LiveRow::default(),
        ceiling: None,
        floor: None,
        pressure: None,
        no_trade: no_trade.map(str::to_owned),
        levels: v2_direction_host::LevelMap::default(),
        conviction: None,
        activity: None,
    };
    let tally = StatusTally::default();
    assert_eq!(tally.read().live, None);
    tally.live(view(Some("VolumeTooLow")));
    tally.live(view(None));
    assert_eq!(tally.read().live, Some(view(Some("VolumeTooLow"))));
    tally.live(view(Some("MoveReverts")));
    assert_eq!(
        tally.read().live.unwrap().no_trade.as_deref(),
        Some("MoveReverts")
    );
}

#[test]
fn the_paths_of_the_taker_and_of_the_resting_entry_are_counted_by_source_and_end() {
    use v2_entry_flow::{PassiveOrder, PassiveResolved, PathOutcome, Resolved, Source};
    let tally = StatusTally::default();
    let taker = |source, outcome| {
        FlowRecord::Resolved(Resolved {
            source,
            side: Direction::Up,
            opened_at_us: T0,
            resolved_at_us: T0 + 1,
            outcome,
        })
    };
    let resting = |filled_at_us: Option<u64>, outcome| {
        let order = PassiveOrder {
            source: Source::Fusion,
            side: Direction::Up,
            placed_at_us: T0,
            limit_price: 100.0,
            target_bps: 20.0,
            stop_bps: 10.0,
        };
        FlowRecord::Passive(PassiveResolved {
            order,
            filled_at_us,
            resolved_at_us: T0 + 1,
            outcome,
        })
    };
    let timeout = PathOutcome::Timeout { return_bps: 1.0 };
    for record in [
        taker(Source::Fusion, PathOutcome::Target),
        taker(Source::Fusion, PathOutcome::Target),
        taker(Source::Clock, PathOutcome::Stop),
        taker(Source::Clock, timeout),
        resting(None, None),
        resting(None, None),
        resting(Some(T0 + 1), Some(PathOutcome::Stop)),
    ] {
        tally.record(&record);
    }
    let flow = tally.read().flow;
    let count =
        |paths: &std::collections::BTreeMap<String, u64>, key: &str| paths.get(key).copied();
    assert_eq!(count(&flow.taker_paths, "fusion_target"), Some(2));
    assert_eq!(count(&flow.taker_paths, "clock_stop"), Some(1));
    assert_eq!(count(&flow.taker_paths, "clock_timeout"), Some(1));
    assert_eq!(count(&flow.passive_paths, "fusion_not_filled"), Some(2));
    assert_eq!(count(&flow.passive_paths, "fusion_stop"), Some(1));
    assert_eq!(flow.passive_paths.len(), 2);
}

#[test]
fn changing_scope_clears_the_previous_live_picture_and_book_observation() {
    let tally = StatusTally::default();
    assert!(tally.set_scope(&std::sync::Arc::from("btc")));
    tally.live(crate::flow_status::LiveView {
        row: v2_direction_host::LiveRow::default(),
        ceiling: None,
        floor: None,
        pressure: None,
        no_trade: Some("previous instrument".into()),
        levels: v2_direction_host::LevelMap::default(),
        conviction: None,
        activity: None,
    });
    tally.observation(false, 3_100_000);
    assert_eq!(tally.read().book_age_us, Some(3_100_000));
    assert!(tally.set_scope(&std::sync::Arc::from("eth")));
    let current = tally.read();
    assert!(current.live.is_none());
    assert_eq!(current.book_age_us, None);
}
