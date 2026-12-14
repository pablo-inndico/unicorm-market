//! Atomic Shadow ownership, recovery and position transitions for one scoped file.
use super::{append_record, database};
use crate::{Recovery, StoreError, flow_ledger, record};
use rusqlite::{Connection, OptionalExtension, TransactionBehavior};
use v2_entry_flow::{FlowRecord, LEDGER_WINDOW_US, LedgerStart, Verdict};
use v2_risk_simulation::OpenState;

fn refused(reason: &str) -> StoreError {
    StoreError::Database(reason.into())
}

pub(super) fn create(db: &Connection) -> Result<(), StoreError> {
    db.execute_batch(
        "CREATE TABLE IF NOT EXISTS shadow_writer(slot INTEGER PRIMARY KEY CHECK(slot=1));
         CREATE TEMP TABLE IF NOT EXISTS shadow_local_lease(slot INTEGER PRIMARY KEY CHECK(slot=1));
         CREATE TABLE IF NOT EXISTS shadow_transition(kind TEXT NOT NULL, opened INTEGER NOT NULL,
         PRIMARY KEY(kind, opened)) WITHOUT ROWID;",
    )
    .map_err(database)
}

fn take_lease(db: &Connection) -> Result<(), StoreError> {
    db.execute("INSERT INTO shadow_writer VALUES(1)", [])
        .map_err(|e| {
            StoreError::Database(format!(
                "Shadow writer busy or previous shutdown unconfirmed: {e}"
            ))
        })?;
    db.execute("INSERT INTO temp.shadow_local_lease VALUES(1)", [])
        .map_err(database)?;
    Ok(())
}

fn verify_owner(db: &Connection) -> Result<(), StoreError> {
    let owns: bool = db.query_row("SELECT EXISTS(SELECT 1 FROM temp.shadow_local_lease) AND EXISTS(SELECT 1 FROM shadow_writer)", [], |r| r.get(0)).map_err(database)?;
    if !owns {
        return Err(refused(
            "this connection does not own the Shadow writer lease",
        ));
    }
    Ok(())
}

pub(super) fn lease(db: &Connection, dirty: bool) -> Result<(), StoreError> {
    let tx = db.unchecked_transaction().map_err(database)?;
    if dirty {
        take_lease(&tx)?;
    } else {
        verify_owner(&tx)?;
        tx.execute("DELETE FROM temp.shadow_local_lease WHERE slot=1", [])
            .map_err(database)?;
        tx.execute("DELETE FROM shadow_writer WHERE slot=1", [])
            .map_err(database)?;
    }
    tx.commit().map_err(database)
}

fn scope_of(db: &Connection) -> Result<Option<String>, StoreError> {
    db.query_row(
        "SELECT identity FROM entry_flow_scope WHERE slot=1",
        [],
        |r| r.get(0),
    )
    .optional()
    .map_err(database)
}

fn slot(db: &Connection) -> Result<Option<OpenState>, StoreError> {
    let text: Option<String> = db
        .query_row(
            "SELECT record FROM execution_open_position WHERE slot=1",
            [],
            |r| r.get(0),
        )
        .optional()
        .map_err(database)?;
    text.as_deref()
        .map(record::decode)
        .transpose()
        .map_err(StoreError::Record)
}

fn watermark(db: &Connection, kind: &str) -> Result<Option<u64>, StoreError> {
    let at: Option<i64> = db
        .query_row(
            "SELECT MAX(opened) FROM shadow_transition WHERE kind=?1",
            [kind],
            |r| r.get(0),
        )
        .map_err(database)?;
    Ok(at.map(i64::cast_unsigned))
}

/// Verify every fact in the same write transaction that grants ownership. A failed
/// recovery rolls back a new scope and cannot remove another producer's dirty lease.
pub(super) fn acquire(db: &mut Connection, fingerprint: u64, scope: &str, now: u64) -> Recovery {
    let tx = db
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(database)?;
    take_lease(&tx)?;
    match scope_of(&tx)? {
        Some(saved) if saved != scope => return Err(refused("foreign Shadow recovery scope")),
        Some(_) => {}
        None => {
            let legacy: bool = tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM entry_flow_record) OR EXISTS(SELECT 1 FROM entry_flow_ledger)
                 OR EXISTS(SELECT 1 FROM execution_open_position) OR EXISTS(SELECT 1 FROM shadow_transition)",
                [], |r| r.get(0)).map_err(database)?;
            if legacy {
                return Err(refused("legacy Shadow history has no verified scope"));
            }
            tx.execute("INSERT INTO entry_flow_scope VALUES(1, ?1)", [scope])
                .map_err(database)?;
        }
    }

    let state = slot(&tx)?;
    let ledger = flow_ledger::load(&tx, fingerprint, now)?;
    if !matches!(ledger, LedgerStart::Restored(_)) {
        return Err(refused("untrusted Shadow limit ledger"));
    }
    let open = watermark(&tx, "open")?;
    let close = watermark(&tx, "close")?;
    if open.is_some() && open > close && state.as_ref().map(|s| s.opened_at_us) != open {
        return Err(refused("missing or mismatched committed Shadow slot"));
    }
    if let Some(last) = close {
        if state.as_ref().is_some_and(|s| s.opened_at_us <= last) {
            return Err(refused("closed Shadow position still in slot"));
        }
        // Pruning runs only when appending a newer close. The most recently
        // allocated ledger row must still exist even if its opening has aged out.
        let accounted: bool = tx
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM entry_flow_ledger WHERE id=(
                SELECT seq FROM sqlite_sequence WHERE name='entry_flow_ledger')
                AND closed_at_us >= ?1)",
                [last.cast_signed()],
                |r| r.get(0),
            )
            .map_err(database)?;
        if !accounted {
            return Err(refused("committed Shadow close missing from ledger"));
        }
    }

    // Compact rows left by the original exact-key scheme, only after verifying the scope.
    for kind in ["open", "close"] {
        tx.execute(
            "DELETE FROM shadow_transition WHERE kind=?1 AND opened < (
            SELECT MAX(opened) FROM shadow_transition WHERE kind=?1)",
            [kind],
        )
        .map_err(database)?;
    }
    tx.commit().map_err(database)?;
    Ok((state, ledger))
}

fn advance(db: &Connection, kind: &str, opened: u64) -> Result<(), StoreError> {
    let opened =
        i64::try_from(opened).map_err(|_| refused("unrepresentable Shadow opening time"))?;
    db.execute("DELETE FROM shadow_transition WHERE kind=?1", [kind])
        .map_err(database)?;
    db.execute(
        "INSERT INTO shadow_transition(kind,opened) VALUES(?1,?2)",
        (kind, opened),
    )
    .map_err(database)?;
    Ok(())
}

fn save(db: &Connection, state: &OpenState) -> Result<(), StoreError> {
    db.execute(
        "INSERT OR REPLACE INTO execution_open_position(slot,record) VALUES(1,?1)",
        [record::encode(state)],
    )
    .map(|_| ())
    .map_err(database)
}

pub(super) fn transition(
    db: &mut Connection,
    fingerprint: u64,
    scope: &str,
    event: Option<&FlowRecord>,
    state: Option<&OpenState>,
) -> Result<(), StoreError> {
    let tx = db
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(database)?;
    verify_owner(&tx)?;
    if scope_of(&tx)?.as_deref() != Some(scope) {
        return Err(refused("foreign Shadow transition"));
    }
    match (event, state) {
        (Some(event @ FlowRecord::Candidate(c)), Some(s))
            if c.verdict == Verdict::Opened && c.at_us == s.opened_at_us =>
        {
            if c.settings_fingerprint != fingerprint {
                return Err(refused("foreign Shadow opening Settings"));
            }
            if watermark(&tx, "open")?.max(watermark(&tx, "close")?) >= Some(c.at_us) {
                return Ok(());
            }
            if slot(&tx)?.is_some() {
                return Err(refused("Shadow opening would replace an active position"));
            }
            advance(&tx, "open", c.at_us)?;
            append_record(&tx, fingerprint, event)?;
            save(&tx, s)?;
        }
        (Some(event @ FlowRecord::Trade(trade)), None) => {
            if watermark(&tx, "close")? >= Some(trade.opened_at_us) {
                return Ok(());
            }
            if slot(&tx)?.is_none_or(|s| s.opened_at_us != trade.opened_at_us) {
                return Err(refused("Shadow close does not match the active position"));
            }
            advance(&tx, "close", trade.opened_at_us)?;
            let since = trade
                .closed_at_us
                .saturating_sub(LEDGER_WINDOW_US)
                .cast_signed();
            tx.execute("DELETE FROM entry_flow_ledger WHERE id IN (SELECT id FROM entry_flow_ledger WHERE closed_at_us < ?1 LIMIT 64)", [since]).map_err(database)?;
            append_record(&tx, fingerprint, event)?;
            tx.execute("DELETE FROM execution_open_position WHERE slot=1", [])
                .map_err(database)?;
        }
        (None, Some(s)) => {
            let current =
                slot(&tx)?.ok_or_else(|| refused("heartbeat for a closed Shadow position"))?;
            if s.opened_at_us != current.opened_at_us {
                return Err(refused("heartbeat for a different Shadow position"));
            }
            if s.last_seen_us > current.last_seen_us {
                save(&tx, s)?;
            }
        }
        _ => return Err(refused("invalid Shadow transition")),
    }
    tx.commit().map_err(database)
}
