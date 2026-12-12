#![cfg(test)]
//! Scoped acknowledgements under backlog, shutdown and failure.
use super::*;

fn bound_position(keys: Arc<OperationSnapshot>, state: OpenState) -> (FlowHost, FlowReader) {
    let (mut host, reader) =
        FlowHost::start(keys.clone(), T0 + SECOND, None, &LedgerStart::fresh())
            .unwrap()
            .unwrap();
    host.require_scope(None, true, (keys, T0 + SECOND));
    host.bind_scope("btc".into());
    let FlowMessage::Bind(_, _, reply) = reader.messages.try_recv().unwrap() else {
        unreachable!()
    };
    reply.send(Ok((Some(state), LedgerStart::fresh()))).unwrap();
    assert!(host.ready());
    (host, reader)
}

pub(super) fn fill_audit_queue(host: &FlowHost) {
    let sample = FlowMessage::Record(FlowRecord::Resumed(v2_entry_flow::Resumption {
        at_us: T0,
        last_seen_us: T0,
        blind_us: 0,
    }));
    while host.publish.try_send(sample.clone()).is_ok() {}
}

#[test]
fn full_queue_retains_one_heartbeat_and_charges_only_unobservable_time_as_blind() {
    let keys = operation(&format!("{BOTH}\ndirection.log_capacity = 16"));
    let state = kept(&keys, T0);
    let (mut host, reader) = bound_position(keys, state);
    feed_from(&mut host, 1, 31);
    fill_audit_queue(&host);
    host.observe(&deep(31));
    assert!(host.pending.is_some());
    let prior_blind = host.flow.port().open_position().unwrap().held_blind_us;
    for second in 32..=35 {
        host.observe(&deep(second));
        host.decide(&instant(second, Some(Direction::Down)), &deep(second));
    }
    assert_eq!(host.saved_us, state.last_seen_us);
    while reader.messages.try_recv().is_ok() {}
    host.blind(T0 + 36 * SECOND);
    let FlowMessage::Transition { ack, .. } = reader.messages.try_recv().unwrap() else {
        panic!("missing reserved heartbeat")
    };
    host.interrupt_generation(T0 + 37 * SECOND);
    assert!(reader.messages.try_recv().is_err());
    assert_eq!(host.saved_us, state.last_seen_us);
    ack.try_send(true).unwrap();
    host.observe(&deep(38));
    assert_eq!(host.saved_us, T0 + 31 * SECOND);
    let recovered = host.flow.port().open_position().unwrap();
    assert_eq!(recovered.last_seen_us, T0 + 38 * SECOND);
    assert_eq!(recovered.held_blind_us - prior_blind, 2 * SECOND);
}

#[test]
fn queued_recovery_reply_after_a_scope_change_cannot_resume_or_confirm() {
    let settings = operation(BOTH);
    let state = kept(&settings, T0);
    let (mut host, reader) = FlowHost::start(settings.clone(), T0, None, &LedgerStart::fresh())
        .unwrap()
        .unwrap();
    host.require_scope(None, true, (settings, T0));
    host.bind_scope("btc".into());
    let FlowMessage::Bind(_, _, reply) = reader.messages.recv().unwrap() else {
        unreachable!()
    };
    host.bind_scope("eth".into());
    reply.send(Ok((Some(state), LedgerStart::fresh()))).unwrap();
    assert!(!host.ready());
    assert!(!host.has_open_position());
}

#[test]
fn a_pending_close_blocks_decisions_and_a_failed_ack_fences_once() {
    let settings = operation(BOTH);
    let state = kept(&settings, T0);
    let (host, reader) = bound_position(settings, state);
    let tally = Arc::new(StatusTally::default());
    let mut host = host.with_tally(tally.clone());
    let mut crossed = deep(1);
    crossed.bids = vec![BookLevel {
        price: 99.6,
        quantity: 5000.0,
    }]
    .into();
    crossed.asks = vec![BookLevel {
        price: 99.7,
        quantity: 5000.0,
    }]
    .into();
    host.observe(&crossed);
    let _resumption = reader.messages.recv().unwrap();
    let FlowMessage::Transition {
        record: Some(FlowRecord::Trade(_)),
        position: None,
        ack,
        ..
    } = reader.messages.try_recv().unwrap()
    else {
        panic!("expected a close")
    };
    assert!(!host.has_open_position());
    feed_from(&mut host, 2, 100);
    assert!(reader.messages.try_recv().is_err());
    assert_eq!(tally.read().authority, 5);
    ack.send(false).unwrap();
    feed_from(&mut host, 100, 200);
    assert!(!host.ready());
    assert_eq!(reader.counters.failures.load(Ordering::Relaxed), 1);
    assert_eq!(tally.read().authority, 6);
    assert!(reader.messages.try_recv().is_err());
}

#[test]
fn dropping_a_host_with_an_unsent_transition_never_declares_clean_shutdown() {
    let keys = operation(&format!("{BOTH}\ndirection.log_capacity = 16"));
    let state = kept(&keys, T0);
    let (mut host, reader) = bound_position(keys, state);
    feed_from(&mut host, 1, 31);
    fill_audit_queue(&host);
    host.observe(&deep(31));
    assert!(host.pending.is_some());
    while reader.messages.try_recv().is_ok() {}
    drop(host);
    assert!(!reader.clean_shutdown.load(Ordering::Acquire));
    assert!(
        reader.messages.try_recv().is_err(),
        "an undelivered heartbeat still owns the dirty lease"
    );
}

#[test]
fn unsent_close_behind_an_enqueued_heartbeat_prevents_clean_shutdown() {
    let keys = operation(&format!("{BOTH}\ndirection.log_capacity = 16"));
    let state = kept(&keys, T0);
    let (mut host, reader) = bound_position(keys, state);
    host.observe(&deep(31));
    fill_audit_queue(&host);
    let mut crossing = deep(32);
    crossing.bids = vec![BookLevel {
        price: 99.5,
        quantity: 5000.0,
    }]
    .into();
    crossing.asks = vec![BookLevel {
        price: 99.6,
        quantity: 5000.0,
    }]
    .into();
    host.observe(&crossing);
    assert!(host.closing.is_some());
    // Keep the heartbeat's ack sender alive but do not confirm it.
    let queued: Vec<_> = reader.messages.try_iter().collect();
    assert_eq!(
        queued
            .iter()
            .filter(|m| matches!(m, FlowMessage::Transition { .. }))
            .count(),
        1
    );
    drop(host);
    assert!(!reader.clean_shutdown.load(Ordering::Acquire));
    assert!(reader.messages.try_recv().is_err());
}

#[test]
fn a_full_audit_queue_at_clean_shutdown_can_be_recovered_after_the_writer_drains() {
    use v2_execution_store::{FlowSink, FlowWriter, SqliteFlowLog};
    let settings = operation(&format!("{BOTH}\ndirection.log_capacity = 16"));
    let path = std::env::temp_dir().join(format!("v2-clean-full-{}.sqlite", std::process::id()));
    let _ = std::fs::remove_file(&path);
    let log = SqliteFlowLog::open(&path, settings.fingerprint()).unwrap();
    let (mut host, reader) = FlowHost::start(settings.clone(), T0, None, &LedgerStart::fresh())
        .unwrap()
        .unwrap();
    host.require_scope(None, true, (settings.clone(), T0));
    host.bind_scope("btc".into());
    // Delay the reader entirely until after producer shutdown.
    fill_audit_queue(&host);
    drop(host);
    let counters = FlowWriter::spawn_with_shutdown(reader.messages, log, reader.clean_shutdown)
        .unwrap()
        .join();
    assert_eq!(counters.failed.load(Ordering::Relaxed), 0);
    let mut restarted = SqliteFlowLog::open(&path, settings.fingerprint()).unwrap();
    assert!(restarted.acquire("btc", T0).is_ok());
    drop(restarted);
    std::fs::remove_file(path).unwrap();
}

#[test]
fn pair_switch_identifies_the_original_run_of_the_fenced_open_position() {
    let keys = operation(BOTH);
    let state = kept(&keys, T0);
    let tally = Arc::new(StatusTally::default());
    let (host, reader) = FlowHost::start(keys.clone(), T0, None, &LedgerStart::fresh())
        .unwrap()
        .unwrap();
    let mut host = host.with_tally(tally.clone());
    host.require_scope(None, true, (keys, T0));
    assert!(tally.set_scope(&"btc".into()));
    host.bind_scope("btc".into());
    let FlowMessage::Bind(_, _, reply) = reader.messages.try_recv().unwrap() else {
        unreachable!()
    };
    reply.send(Ok((Some(state), LedgerStart::fresh()))).unwrap();
    assert!(host.ready());
    host.bind_scope("eth".into());
    assert!(tally.set_scope(&"eth".into()));
    let view = tally.read();
    assert_eq!(view.scope.as_deref(), Some("eth"));
    assert_eq!(view.shadow_scope.as_deref(), Some("btc"));
    assert!(view.open_position);
    assert_eq!(view.authority, 3);
    assert!(!host.ready());
}
