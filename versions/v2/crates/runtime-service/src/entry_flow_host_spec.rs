//! The chain host runs after acceptance and can never hold it up.
use std::sync::atomic::Ordering;

use v2_entry_flow::{Direction, FlowRecord, Instant, LedgerStart, Source, StartError, Verdict};
use v2_execution_store::FlowMessage;
use v2_runtime_core::{BookLevel, MarketStateSnapshot};

use super::*;
use crate::direction_owner::spec::{T0, market, operation};

const SECOND: u64 = 1_000_000;
const BOTH: &str = "direction.mode = measure\nexecution.mode = shadow";

/// A valid deep book `second` seconds after `T0`.
fn deep(second: u64) -> MarketStateSnapshot {
    let level = |price, quantity| BookLevel { price, quantity };
    MarketStateSnapshot {
        bids: vec![level(99.999, 5_000.0)].into(),
        asks: vec![level(100.001, 5_000.0)].into(),
        ..market(second * SECOND)
    }
}

fn instant(second: u64, side: Option<Direction>) -> Instant {
    Instant {
        at_us: T0 + second * SECOND,
        side,
        ceiling_bps: None,
        floor_bps: None,
        settings_fingerprint: 0,
    }
}

/// Feeds `seconds` of a quiet market in which the fusion always says up.
fn feed(host: &mut FlowHost, seconds: u64) {
    for second in 0..seconds {
        let market = deep(second);
        host.observe(&market);
        host.decide(&instant(second, Some(Direction::Up)), &market);
    }
}

#[test]
fn the_host_exists_only_when_both_modes_ask_for_it_and_real_stops_the_start() {
    let started = |text: &str| {
        FlowHost::start(operation(text), T0, None, &LedgerStart::fresh()).map(|host| host.is_some())
    };
    assert_eq!(started(""), Ok(false));
    assert_eq!(started("direction.mode = measure"), Ok(false));
    assert_eq!(started("execution.mode = shadow"), Ok(false));
    assert_eq!(started(BOTH), Ok(true));
    let refused = started("direction.mode = measure\nexecution.mode = real");
    assert_eq!(refused, Err(StartError::RealExecutionDisabled));
    assert_eq!(refused.unwrap_err().to_string(), "real execution disabled");
}

#[test]
fn every_candidate_of_the_chain_is_published_from_the_accepted_snapshots() {
    let (mut host, reader) = FlowHost::start(operation(BOTH), T0, None, &LedgerStart::fresh())
        .unwrap()
        .unwrap();
    feed(&mut host, 700);
    let mut candidates = Vec::new();
    while let Ok(message) = reader.messages.try_recv() {
        match message {
            FlowMessage::Record(FlowRecord::Candidate(candidate)) => candidates.push(candidate),
            other => panic!("{other:?}"),
        }
    }
    let count = |source| candidates.iter().filter(|c| c.source == source).count();
    // One control candidate per minute and one of the fusion per half.
    assert_eq!((count(Source::Clock), count(Source::Fusion)), (12, 24));
    assert_eq!(candidates[0].verdict, Verdict::NoBarriers);
    // With volatility known the control is followed and the fusion,
    // without a calibrated probability, is vetoed by Risk on its utility.
    let last = |source| {
        candidates
            .iter()
            .rev()
            .find(|c| c.source == source)
            .unwrap()
    };
    assert_eq!(last(Source::Clock).verdict, Verdict::Observed);
    assert!(matches!(&last(Source::Fusion).verdict, Verdict::Vetoed(rules) if rules.len() == 1));
    assert_eq!(
        (
            last(Source::Fusion).mid,
            last(Source::Fusion).spread_bps > 0.19
        ),
        (100.0, true)
    );
    assert_eq!(reader.counters.published.load(Ordering::Acquire), 36);
    assert_eq!(reader.counters.dropped.load(Ordering::Acquire), 0);
    // An invalid book yields nothing.
    let mut broken = deep(701);
    broken.validity = v2_runtime_core::BookValidity::GapDetected;
    host.decide(&instant(760, Some(Direction::Up)), &broken);
    assert!(reader.messages.try_recv().is_err());
}

#[test]
fn a_store_that_takes_nothing_costs_records_and_never_time() {
    let text = format!("{BOTH}\ndirection.log_capacity = 16");
    let (mut host, reader) = FlowHost::start(operation(&text), T0, None, &LedgerStart::fresh())
        .unwrap()
        .unwrap();
    // Nobody reads: the channel fills and the chain goes on.
    feed(&mut host, 1_500);
    let (published, dropped) = (&reader.counters.published, &reader.counters.dropped);
    assert_eq!(published.load(Ordering::Acquire), 16);
    assert!(dropped.load(Ordering::Acquire) > 50);
    assert_eq!(reader.counters.failures.load(Ordering::Acquire), 0);
}
