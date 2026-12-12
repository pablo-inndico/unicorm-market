#![cfg(test)]
//! Deterministically stop the actual writer before each SQLite transition.
use super::*;
use std::sync::mpsc::{Receiver, SyncSender, sync_channel};
use std::time::{Duration, Instant as WallClock};
use v2_execution_store::{FlowSink, FlowWriter, Recovery, SqliteFlowLog, StoreError};

struct PausedWrites {
    log: SqliteFlowLog,
    entered: SyncSender<()>,
    permit: Receiver<()>,
}

impl FlowSink for PausedWrites {
    fn transition(
        &mut self,
        scope: &str,
        record: Option<&FlowRecord>,
        state: Option<&OpenState>,
    ) -> Result<(), StoreError> {
        self.entered.send(()).unwrap();
        self.permit
            .recv_timeout(Duration::from_secs(10))
            .map_err(|_| StoreError::Database("test writer interrupted".into()))?;
        self.log.transition(scope, record, state)
    }
    fn acquire(&mut self, scope: &str, now: u64) -> Recovery {
        self.log.acquire(scope, now)
    }
    fn claim_scope(&mut self, scope: &str) -> Result<(), StoreError> {
        self.log.claim_scope(scope)
    }
    fn recovery(&self, now: u64) -> Recovery {
        self.log.recovery(now)
    }
    fn lease(&mut self, dirty: bool) -> Result<(), StoreError> {
        self.log.lease(dirty)
    }
    fn append(&mut self, record: &FlowRecord) -> Result<(), StoreError> {
        self.log.append(record)
    }
    fn position(&mut self, state: Option<&OpenState>) -> Result<(), StoreError> {
        self.log.position(state)
    }
}

fn until(mut check: impl FnMut() -> bool) {
    let deadline = WallClock::now() + Duration::from_secs(5);
    while !check() {
        assert!(WallClock::now() < deadline, "timed out waiting for writer");
        std::thread::yield_now();
    }
}

fn priced(second: u64, mid: f64) -> MarketStateSnapshot {
    let level = |price| {
        vec![BookLevel {
            price,
            quantity: 5_000.0,
        }]
        .into()
    };
    MarketStateSnapshot {
        bids: level(mid * 0.99999),
        asks: level(mid * 1.00001),
        ..deep(second)
    }
}

#[test]
fn blocked_heartbeat_preserves_the_stop_crossing_through_rebound_and_restart() {
    exercise_blocked_heartbeat(false);
}

#[test]
fn failed_heartbeat_fences_the_dependent_close_and_preserves_dirty_recovery() {
    exercise_blocked_heartbeat(true);
}

fn exercise_blocked_heartbeat(fail: bool) {
    let keys = operation(BOTH);
    let path = std::env::temp_dir().join(format!(
        "v2-pending-stop-{}-{fail}.sqlite",
        std::process::id()
    ));
    let _ = std::fs::remove_file(&path);
    let mut log = SqliteFlowLog::open(&path, keys.fingerprint()).unwrap();
    let state = kept(&keys, T0);
    log.claim_scope("btc").unwrap();
    log.position(Some(&state)).unwrap();
    let (entered, writing) = sync_channel(2);
    let (permit, resume) = sync_channel(2);
    let (mut host, reader) =
        FlowHost::start(keys.clone(), T0 + SECOND, None, &LedgerStart::fresh())
            .unwrap()
            .unwrap();
    let counts = reader.counters.clone();
    let writer = FlowWriter::spawn_with_shutdown(
        reader.messages,
        PausedWrites {
            log,
            entered,
            permit: resume,
        },
        reader.clean_shutdown,
    )
    .unwrap();
    let tally = Arc::new(StatusTally::default());
    host = host.with_tally(tally.clone());
    host.require_scope(Some("btc".into()), true, (keys.clone(), T0 + SECOND));
    host.bind_scope("btc".into());
    until(|| host.ready());
    host.observe(&deep(1));
    host.observe(&deep(31));
    writing.recv_timeout(Duration::from_secs(5)).unwrap();
    assert_eq!(host.saved_us, state.last_seen_us);
    host.observe(&priced(32, 99.6));
    host.observe(&deep(33));
    assert!(
        !host.has_open_position(),
        "fresh stop crossing lost behind heartbeat"
    );
    feed_from(&mut host, 34, 546);
    assert!(!host.ready());
    let inspect = SqliteFlowLog::open(&path, keys.fingerprint()).unwrap();
    assert_eq!(inspect.open_position().unwrap(), Some(state));
    if fail {
        drop(permit);
        until(|| {
            assert!(!host.ready());
            host.failed
        });
        feed_from(&mut host, 546, 1058);
        assert_eq!(tally.read().authority, 6);
        assert_eq!(counts.failures.load(Ordering::Relaxed), 1);
        drop(host);
        assert_eq!(writer.join().failed.load(Ordering::Relaxed), 2);
        assert!(inspect.rows().unwrap().iter().all(|r| r.kind != "trade"));
        assert_eq!(inspect.open_position().unwrap(), Some(state));
        assert_eq!(
            inspect.ledger(T0 + 1058 * SECOND).unwrap(),
            LedgerStart::fresh()
        );
        drop(inspect);
        let mut restarted = SqliteFlowLog::open(&path, keys.fingerprint()).unwrap();
        assert!(restarted.acquire("btc", T0 + 1058 * SECOND).is_err());
        drop(restarted);
        std::fs::remove_file(path).unwrap();
        return;
    }
    permit.send(()).unwrap();
    until(|| {
        assert!(!host.ready());
        writing.try_recv().is_ok()
    });
    assert_eq!(
        inspect.open_position().unwrap().unwrap().last_seen_us,
        T0 + 31 * SECOND
    );
    feed_from(&mut host, 546, 1058);
    assert!(!host.ready());
    permit.send(()).unwrap();
    until(|| host.ready());
    assert_eq!(host.saved_us, T0 + 32 * SECOND);
    assert_eq!(
        counts.published.load(Ordering::Relaxed),
        3,
        "resumption, heartbeat and close only"
    );
    drop(host);
    assert_eq!(writer.join().failed.load(Ordering::Relaxed), 0);
    let trades: Vec<_> = inspect
        .rows()
        .unwrap()
        .into_iter()
        .filter(|r| r.kind == "trade")
        .collect();
    assert_eq!(trades.len(), 1);
    drop(inspect);
    let mut restarted = SqliteFlowLog::open(&path, keys.fingerprint()).unwrap();
    let (slot, LedgerStart::Restored(closes)) =
        restarted.acquire("btc", T0 + 1058 * SECOND).unwrap()
    else {
        panic!("expected verified recovery")
    };
    assert!(slot.is_none());
    assert_eq!(closes.len(), 1);
    assert_eq!(closes[0].closed_at_us, T0 + 32 * SECOND);
    assert!(closes[0].by_stop);
    assert!(restarted.transition("btc", None, Some(&state)).is_err());
    assert!(restarted.open_position().unwrap().is_none());
    restarted.lease(false).unwrap();
    drop(restarted);
    std::fs::remove_file(path).unwrap();
}

// Warm the normal decision path until a calibrated candidate opens through Risk.
fn unacknowledged_open() -> (FlowHost, FlowReader, SyncSender<bool>, OpenState, u64) {
    let keys = operation(BOTH);
    let (mut host, reader) = FlowHost::start(keys.clone(), T0, None, &LedgerStart::fresh())
        .unwrap()
        .unwrap();
    host.require_scope(None, true, (keys, T0));
    host.bind_scope("btc".into());
    let FlowMessage::Bind(_, _, reply) = reader.messages.try_recv().unwrap() else {
        unreachable!()
    };
    reply.send(Ok((None, LedgerStart::fresh()))).unwrap();
    assert!(host.ready());
    for second in 0..12_000 {
        let phase = second % 600;
        let rising = phase < 300;
        let leg = (if rising { phase } else { 600 - phase }) as f64 / 300.0;
        let book = priced(second, 100_000.0 * (0.004 * leg).exp());
        let direction = if rising {
            Direction::Up
        } else {
            Direction::Down
        };
        host.observe(&book);
        host.decide(
            &instant(second, (phase % 300 < 100).then_some(direction)),
            &book,
        );
        while let Ok(message) = reader.messages.try_recv() {
            if let FlowMessage::Transition {
                record: Some(FlowRecord::Candidate(c)),
                position: Some(s),
                ack,
                ..
            } = message
            {
                assert_eq!(c.verdict, Verdict::Opened);
                return (host, reader, ack, s, second);
            }
        }
    }
    panic!("fixture did not reach an approved opening");
}

#[test]
fn unacknowledged_open_supervises_stop_and_keeps_a_single_close_on_a_full_queue() {
    let (mut host, reader, opening_ack, position, at) = unacknowledged_open();
    // First fresh observation confirms venue protection before the price crosses.
    host.observe(&priced(at + 1, position.midpoint));
    assert!(
        host.flow
            .port()
            .open_position()
            .unwrap()
            .protection_confirmed
    );
    super::authority_spec::fill_audit_queue(&host);
    let through = position.midpoint * (1.0 - position.side.sign() * 0.01);
    host.observe(&priced(at + 2, through));
    host.observe(&priced(at + 3, position.midpoint));
    assert!(!host.has_open_position());
    assert!(host.closing.is_some());
    assert!(!host.ready());
    // The first ack cannot release admission while the retained close has no writer slot.
    opening_ack.send(true).unwrap();
    assert!(!host.ready());
    assert_eq!(host.saved_us, position.opened_at_us);
    while reader.messages.try_recv().is_ok() {}
    assert!(!host.ready());
    let FlowMessage::Transition {
        record: Some(FlowRecord::Trade(report)),
        position: None,
        ack,
        ..
    } = reader.messages.try_recv().unwrap()
    else {
        panic!("expected the retained close")
    };
    assert_eq!(report.opened_at_us, position.opened_at_us);
    assert_eq!(report.closed_at_us, T0 + (at + 2) * SECOND);
    assert_eq!(report.exit, v2_risk_simulation::ExitReason::VenueStop);
    assert!(reader.messages.try_recv().is_err());
    ack.send(true).unwrap();
    assert!(host.ready());
}
