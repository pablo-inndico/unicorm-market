//! The direction owner feeds the simulation chain, and is the same owner
//! without it.
use std::sync::atomic::Ordering;

use v2_entry_flow::{FlowRecord, LedgerStart, Source};
use v2_execution_store::FlowMessage;
use v2_runtime_core::EvidenceSnapshot;

use super::spec::{T0, depth, market, operation};
use super::*;
use crate::entry_flow_host::FlowHost;

const BOTH: &str = "direction.mode = measure\nexecution.mode = shadow";

/// The instants of the records an owner publishes over `seconds` of a
/// quiet market, with or without the chain.
fn instants(mut owner: DirectionOwner, reader: &DirectionReader, seconds: u64) -> Vec<u64> {
    let evidence = EvidenceSnapshot::unavailable();
    for tenth in 0..seconds * 10 {
        let after_us = tenth * 100_000;
        owner.observe(&depth(after_us), &market(after_us), &evidence);
    }
    reader
        .records
        .try_iter()
        .map(|record| record.instant_us())
        .collect()
}

#[test]
fn the_owner_hands_every_measurement_to_the_chain_and_publishes_the_same_records() {
    let settings = operation(BOTH);
    let (host, flow) = FlowHost::start(settings.clone(), T0, None, &LedgerStart::fresh())
        .unwrap()
        .unwrap();
    let (owner, reader) = DirectionOwner::start(settings.clone()).unwrap();
    let with_chain = instants(owner.with_flow(Some(host)), &reader, 180);
    // One measurement per second, and the clock control once per minute.
    assert_eq!(with_chain.len(), 180);
    let mut clock = Vec::new();
    for message in flow.messages.try_iter() {
        match message {
            FlowMessage::Record(FlowRecord::Candidate(candidate)) => {
                assert_eq!(candidate.source, Source::Clock);
                clock.push(candidate.at_us);
            }
            other => panic!("{other:?}"),
        }
    }
    assert_eq!(clock, [T0, T0 + 60_000_000, T0 + 120_000_000]);
    assert_eq!(flow.counters.failures.load(Ordering::Acquire), 0);
    // Without the chain the owner publishes exactly the same records.
    let (owner, reader) = DirectionOwner::start(operation("direction.mode = measure")).unwrap();
    assert_eq!(instants(owner, &reader, 180), with_chain);
}

#[test]
fn duplicate_and_late_crossings_cannot_fill_a_resting_order() {
    use v2_entry_flow::PathOutcome;
    use v2_runtime_core::{AggressorSide, AggressorTradeEvent, SourceIdentity, SourceVenue};
    let settings = operation(&format!(
        "{BOTH}\nbarriers.min_span_secs = 20\nbarriers.min_samples = 16\ncadence.baseline_period_secs = 10"
    ));
    let (mut host, flow) = FlowHost::start(settings.clone(), T0, None, &LedgerStart::fresh())
        .unwrap()
        .unwrap();
    let (owner, _direction) = DirectionOwner::start(settings).unwrap();
    let evidence = EvidenceSnapshot::unavailable();
    for second in 0..=60 {
        let dt = second * 1_000_000;
        let book = market(dt);
        host.observe(&book);
        host.decide(
            &v2_entry_flow::Instant {
                at_us: T0 + dt,
                side: None,
                ceiling_bps: None,
                floor_bps: None,
                channel: None,
                strength: 0.0,
                settings_fingerprint: 0,
                push: None,
                continues: None,
                picture: v2_direction_host::Picture::default(),
                thesis: None,
            },
            &book,
        );
    }
    let placed = T0 + 60_000_000;
    let side = flow
        .messages
        .try_iter()
        .find_map(|msg| match msg {
            FlowMessage::Record(FlowRecord::Candidate(c))
                if c.at_us == placed && c.source == Source::Clock && c.barriers.is_some() =>
            {
                Some(c.side)
            }
            _ => None,
        })
        .expect("a placed control candidate");
    let mut owner = owner.with_flow(Some(host));
    let book = market(60_000_000);
    let trade = |offset, seq, price| {
        MarketEvent::AggressorTrade(AggressorTradeEvent {
            source: SourceIdentity {
                venue: SourceVenue::FuturesPerpetual,
                instrument: book.symbol.clone(),
                sequence: seq,
                event_time_us: placed + offset,
                receive_time_us: book.last_receive_time_us + offset,
                source_revision: 1,
                source_fingerprint: 1,
            },
            side: AggressorSide::Sell,
            price,
            quantity: 1.0,
        })
    };
    let crossing = 100.0 - 5.0 * side.sign();
    owner.observe(&trade(10, 1, 100.0), &book, &evidence);
    owner.observe(&trade(11, 1, crossing), &book, &evidence);
    // A crossing print from a grid step that already closed is late.
    owner.observe(&depth(62_500_000), &market(62_500_000), &evidence);
    owner.observe(&trade(1_000_000, 2, crossing), &book, &evidence);
    assert_eq!(owner.counters.late.load(Ordering::Relaxed), 1);
    let mut rebuilt = market(63_000_000);
    rebuilt.source_generation += 1;
    owner.observe(&depth(63_000_000), &rebuilt, &evidence);
    let resting = flow
        .messages
        .try_iter()
        .find_map(|msg| match msg {
            FlowMessage::Record(FlowRecord::Passive(r)) if r.order.placed_at_us == placed => {
                Some(r)
            }
            _ => None,
        })
        .expect("the pending order was censored at reconstruction");
    assert_eq!(
        (resting.filled_at_us, resting.outcome),
        (None, Some(PathOutcome::Censored))
    );
}

#[test]
fn a_risk_approved_open_keeps_its_original_scope_through_a_session_switch() {
    use std::time::{Duration, Instant as Clock};
    use v2_entry_flow::{Direction, Instant};
    use v2_execution_store::SqliteFlowLog;
    use v2_runtime_core::{BookLevel, SettingsCandidate, SettingsPort};
    struct Run(std::path::PathBuf);
    impl Drop for Run {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    let folder = Run(std::env::temp_dir().join(format!("qa-pair-switch-{}", std::process::id())));
    std::fs::create_dir(&folder.0).unwrap();
    let path = folder.0.join("entry-flow.sqlite");
    let keys = operation(&format!("{BOTH}\nbarriers.target_cost_multiple = 5"));
    let port = SettingsPort::new();
    port.apply(SettingsCandidate::minimal("BTCUSDT")).unwrap();
    let btc = port.open_session().unwrap();
    let scope = v2_direction_host::measurement_scope(&btc, &keys);
    let (mut host, keep) = crate::entry_flow_start::start_flow(&keys, Some(&path), T0)
        .unwrap()
        .unwrap();
    host.bind_scope(scope.clone().into());
    let deadline = Clock::now() + Duration::from_secs(10);
    let wait = |h: &mut FlowHost| {
        while !h.ready() {
            assert!(Clock::now() < deadline, "storage authority timed out");
            std::thread::yield_now();
        }
    };
    wait(&mut host);
    let mut opened = None;
    for second in 0..12_000u64 {
        let phase = second % 600;
        let leg = if phase < 300 { phase } else { 600 - phase } as f64 / 300.0;
        let mid = 100_000.0 * (0.004 * leg).exp();
        let dt = second * 1_000_000;
        let mut book = market(dt);
        let levels = |sign: f64| {
            [0.0, 1.0, 2.0].map(|step| BookLevel {
                price: mid * (1.0 + sign * 0.00001) + sign * step,
                quantity: 50.0,
            })
        };
        book.bids = levels(-1.0).to_vec().into();
        book.asks = levels(1.0).to_vec().into();
        host.observe(&book);
        let side = (phase % 300 < 100).then_some(if phase < 300 {
            Direction::Up
        } else {
            Direction::Down
        });
        host.decide(
            &Instant {
                at_us: T0 + dt,
                side,
                ceiling_bps: None,
                floor_bps: None,
                channel: None,
                strength: 0.0,
                settings_fingerprint: keys.fingerprint(),
                push: None,
                continues: None,
                picture: v2_direction_host::Picture::default(),
                thesis: None,
            },
            &book,
        );
        if host.has_open_position() {
            wait(&mut host);
            opened = Some(T0 + dt);
            break;
        }
    }
    let opened = opened.expect("a sided candidate qualified through the independent Risk veto");
    port.close_session().unwrap();
    port.apply(SettingsCandidate::minimal("ETHUSDT")).unwrap();
    let eth = port.open_session().unwrap();
    host.bind_scope(v2_direction_host::measurement_scope(&eth, &keys).into());
    let mut other = market(opened - T0 + 1_000_000);
    other.symbol = "ETHUSDT".into();
    host.observe(&other);
    drop(host);
    keep.writer.join();
    let log = SqliteFlowLog::open(&path, keys.fingerprint()).unwrap();
    assert_eq!(
        log.recovery_scope().unwrap().as_deref(),
        Some(scope.as_str())
    );
    assert_eq!(log.open_position().unwrap().unwrap().opened_at_us, opened);
    assert!(log.rows().unwrap().iter().all(|r| r.kind != "trade"));
}
