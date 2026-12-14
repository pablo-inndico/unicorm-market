#![cfg(test)]
//! The chain host runs after acceptance and can never hold it up.
use std::sync::atomic::Ordering;

use v2_entry_flow::{Direction, FlowRecord, Instant, LedgerStart, Source, StartError, Verdict};
use v2_execution_economics::{BookDepthImpact, sweep_impact};
use v2_execution_store::FlowMessage;
use v2_risk_simulation::{EntryView, Session, Tick, TradeReport};
use v2_runtime_core::{BookLevel, MarketStateSnapshot};

use super::*;
use crate::direction_owner::spec::{T0, market, operation};

const SECOND: u64 = 1_000_000;
/// Measuring over the shadow port, with a target of five times the cost
/// so that the quiet market of these specs is offered to Risk.
const BOTH: &str =
    "direction.mode = measure\nexecution.mode = shadow\nbarriers.target_cost_multiple = 5";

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
        channel: None,
        strength: 0.0,
        settings_fingerprint: 0,
        push: None,
        continues: None,
        picture: v2_direction_host::Picture::default(),
        thesis: None,
    }
}

/// Feeds `seconds` of a quiet market in which the fusion always says up.
fn feed(host: &mut FlowHost, seconds: u64) {
    feed_from(host, 0, seconds);
}

fn feed_from(host: &mut FlowHost, from: u64, seconds: u64) {
    for second in from..seconds {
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
    let (mut candidates, mut unfilled) = (Vec::new(), 0);
    while let Ok(message) = reader.messages.try_recv() {
        match message {
            FlowMessage::Record(FlowRecord::Candidate(candidate)) => candidates.push(candidate),
            // The resting variant of a candidate that nobody traded through.
            FlowMessage::Record(FlowRecord::Passive(resting)) => {
                assert_eq!(resting.filled_at_us, None);
                unfilled += 1;
            }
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
    assert_eq!(
        reader.counters.published.load(Ordering::Acquire),
        36 + unfilled
    );
    // Fed trades through the touch, a resting entry is filled instead.
    host.traded(T0 + 700 * 1_000_000, 99.0);
    host.traded(T0 + 700 * 1_000_000, 101.0);
    feed_from(&mut host, 700, 1_400);
    let mut filled = 0;
    while let Ok(message) = reader.messages.try_recv() {
        if let FlowMessage::Record(FlowRecord::Passive(resting)) = message {
            filled += u64::from(resting.filled_at_us == Some(T0 + 700 * 1_000_000));
        }
    }
    assert!(filled > 0);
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

/// A port with a position opened at `at_us` over a mid of 100 and seen
/// again, protected, half a second later.
fn opened(settings: &OperationSnapshot, at_us: u64) -> ShadowExecution {
    let mut terms = v2_entry_flow::session_terms(&settings.execution);
    (terms.target_distance_bps, terms.stop_distance_bps) = (30.0, 16.0);
    let mut port = ShadowExecution::new(Session::new(terms, at_us));
    let levels = [v2_execution_economics::BookLevel {
        price: 100.0,
        quantity: 1e6,
    }];
    let view = EntryView {
        side: terms.side,
        midpoint: 100.0,
        spread_bps: Some(0.2),
        book_age_us: Some(0),
        book_valid: true,
        impact: &BookDepthImpact {
            bids: &levels,
            asks: &levels,
        },
    };
    assert!(port.open("fusion", &view).is_ok());
    assert_eq!(port.observe(&tick(at_us + SECOND / 2, 100.0)), Ok(None));
    port
}

fn tick(now_us: u64, mark: f64) -> Tick {
    Tick {
        now_us,
        mark: Some(mark),
        observable: true,
        passive_touch: None,
        spread_bps: Some(0.2),
        exit_impact: sweep_impact(
            &[v2_execution_economics::BookLevel {
                price: mark,
                quantity: 1e6,
            }],
            30.0,
        ),
    }
}

/// The position a previous process left open at `at_us`.
pub(crate) fn kept(settings: &OperationSnapshot, at_us: u64) -> OpenState {
    opened(settings, at_us).open_position().unwrap()
}

/// A trade opened at `at_us` and closed by its stop one second later.
pub(crate) fn stopped(settings: &OperationSnapshot, at_us: u64) -> TradeReport {
    let mut port = opened(settings, at_us);
    port.observe(&tick(at_us + SECOND, 99.8))
        .unwrap()
        .expect("stopped")
}

#[test]
fn an_open_position_is_saved_once_per_heartbeat_of_exchange_time() {
    let saves = |text: &str| {
        let settings = operation(text);
        let state = kept(&settings, T0);
        let ledger = LedgerStart::fresh();
        let (mut host, reader) = FlowHost::start(settings, T0 + SECOND, Some(&state), &ledger)
            .unwrap()
            .unwrap();
        host.bind_scope("fixture".into());
        let mut saved = Vec::new();
        let mut resumed = 0;
        for second in 1..=95 {
            host.observe(&deep(second));
            while let Ok(message) = reader.messages.try_recv() {
                match message {
                    FlowMessage::Transition {
                        position: Some(state),
                        ack,
                        ..
                    } => {
                        saved.push(state.last_seen_us - T0);
                        ack.try_send(true).unwrap();
                    }
                    FlowMessage::Record(FlowRecord::Resumed(_)) => resumed += 1,
                    other => panic!("{other:?}"),
                }
            }
        }
        assert!(host.has_open_position());
        assert_eq!(resumed, 1);
        saved
    };
    // Thirty seconds by default: a crash loses at most one period.
    assert_eq!(saves(BOTH), [31 * SECOND, 61 * SECOND, 91 * SECOND]);
    let fast = format!("{BOTH}\nexecution.heartbeat_us = 10000000");
    assert_eq!(saves(&fast).len(), 9);
}

#[test]
fn observation_uses_receive_age_and_borrows_depth_past_l50() {
    let mut b = deep(1);
    b.bids = vec![
        BookLevel {
            price: 99.0,
            quantity: 1.0
        };
        80
    ]
    .into();
    let receive = b.last_receive_time_us;
    let fresh = observation_book(&b, receive + 75, 100).unwrap();
    assert_eq!(fresh.age_us, 75);
    assert_eq!(fresh.bids.as_ptr(), b.bids.as_ptr());
    assert_eq!(fresh.bids.len(), 80);
    assert!(observation_book(&b, receive + 101, 100).is_none());
    assert!(observation_book(&b, receive - 1, 100).is_none());
}

#[path = "entry_flow_authority_spec.rs"]
mod authority_spec;

#[path = "entry_flow_supervision_spec.rs"]
mod supervision;
