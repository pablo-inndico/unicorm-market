#![cfg(test)]
//! The owner writes its slow memory beside the run and a new owner
//! resumes from it.
use v2_runtime_core::EvidenceSnapshot;

use super::spec::{T0, depth, market, operation};
use super::warm::{MAX_GAP_US, WarmSink, read};
use super::*;

const SECOND: u64 = 1_000_000;

#[test]
fn a_new_owner_resumes_the_memory_the_old_one_wrote() {
    let path = std::env::temp_dir().join(format!("v2-warm-{}.bin", std::process::id()));
    let _ = std::fs::remove_file(&path);
    let (owner, _reader) = DirectionOwner::start(operation("direction.mode = measure")).unwrap();
    let mut owner = owner.with_warm_sink(Some(WarmSink::spawn(path.clone()).unwrap()));
    let evidence = EvidenceSnapshot::unavailable();
    for second in 1..=40 {
        owner.observe(&depth(second * SECOND), &market(second * SECOND), &evidence);
    }
    let written = (0..200).find_map(|_| {
        std::thread::sleep(std::time::Duration::from_millis(10));
        read(&path).filter(|warmth| warmth.samples.len() >= 30)
    });
    let warmth = written.expect("the memory was written after 30 s of exchange time");
    let (mut new, _reader) = DirectionOwner::start(operation("direction.mode = measure")).unwrap();
    let newest = warmth.samples.last().unwrap().at_us;
    assert!(
        new.resume(warmth.clone(), newest + MAX_GAP_US + 1).is_err(),
        "too old"
    );
    assert_eq!(
        new.resume(warmth.clone(), newest + SECOND),
        Ok(warmth.samples.len())
    );
    assert_eq!(new.state.grid().newest().map(|s| s.at_us), Some(newest));
    assert!(newest > T0);
    let _ = std::fs::remove_file(&path);
}

#[test]
fn the_status_warm_up_counts_the_resumed_history() {
    use crate::flow_status::StatusTally;
    let (old, _reader) = DirectionOwner::start(operation("direction.mode = measure")).unwrap();
    let mut old = old;
    let evidence = EvidenceSnapshot::unavailable();
    for second in 1..=40 {
        old.observe(&depth(second * SECOND), &market(second * SECOND), &evidence);
    }
    let warmth = old.state.warmth();
    let tally = Arc::new(StatusTally::default());
    let (new, _reader) = DirectionOwner::start(operation("direction.mode = measure")).unwrap();
    let mut new = new.with_tally(Arc::clone(&tally));
    new.resume(warmth, T0 + 41 * SECOND).unwrap();
    new.observe(&depth(41 * SECOND), &market(41 * SECOND), &evidence);
    let read = tally.read();
    assert_eq!(
        read.first_event_us,
        Some(T0 + SECOND),
        "the history, not the process"
    );
}

#[test]
fn a_warm_start_seeds_the_chain_it_feeds() {
    let text = "direction.mode = measure\nexecution.mode = shadow";
    let (old, _reader) = DirectionOwner::start(operation(text)).unwrap();
    let mut old = old;
    let evidence = EvidenceSnapshot::unavailable();
    for second in 1..=40 {
        old.observe(&depth(second * SECOND), &market(second * SECOND), &evidence);
    }
    let warmth = old.state.warmth();
    let with_book = warmth.samples.iter().filter(|s| s.book.is_some()).count();
    assert!(with_book > 30, "{with_book}");
    let (new, _reader) = DirectionOwner::start(operation(text)).unwrap();
    let ledger = v2_entry_flow::LedgerStart::fresh();
    let started = crate::entry_flow_host::FlowHost::start(operation(text), T0, None, &ledger);
    let (flow, _flow_reader) = started.unwrap().unwrap();
    let flow = Some(flow);
    let mut new = new.with_flow(flow);
    assert!(new.resume(warmth, T0 + 41 * SECOND).is_ok());
    assert_eq!(new.flow.as_ref().map(|f| f.seeded()), Some(with_book));
}

#[test]
fn a_forced_close_behind_the_depth_is_summed_and_moves_no_clock() {
    use v2_runtime_core::{AggressorSide, LiquidationEvent, SourceIdentity, SourceVenue};
    let (mut owner, _reader) =
        DirectionOwner::start(operation("direction.mode = measure")).unwrap();
    let evidence = EvidenceSnapshot::unavailable();
    owner.observe(&depth(10 * SECOND), &market(10 * SECOND), &evidence);
    let clock = owner.last_observation_us;
    let order = MarketEvent::Liquidation(LiquidationEvent {
        source: SourceIdentity {
            venue: SourceVenue::FuturesPerpetual,
            instrument: "BTCUSDT".into(),
            sequence: 1,
            event_time_us: T0 + 9 * SECOND,
            receive_time_us: T0 + 10 * SECOND,
            source_revision: 1,
            source_fingerprint: 1,
        },
        side: AggressorSide::Sell,
        price: 100.0,
        original_quantity: 3.0,
        filled_quantity: 3.0,
        partial_coverage: true,
    });
    owner.observe(&order, &market(10 * SECOND), &evidence);
    assert_eq!(owner.closes.take()[0], ("liq_longs", 300.0));
    assert_eq!(owner.last_observation_us, clock);
}
