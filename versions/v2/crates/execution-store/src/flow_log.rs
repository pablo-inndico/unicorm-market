//! SQLite log of the simulation chain: every candidate, its verdict with
//! the vetoing rules, every resolved path and every closed trade, each
//! row stamped with the fingerprint of the settings in force. It shares
//! its file with the open-position slot, so one writer keeps both.
use rusqlite::{Connection, OptionalExtension, params};
use v2_entry_flow::{FlowRecord, LedgerClose, LedgerStart};
use v2_measurement_storage::{Lane, Retention};
use v2_risk_simulation::OpenState;

use crate::{SqlitePositionStore, StoreError, flow_ledger, flow_rows as rows};

#[path = "flow_durable.rs"]
mod durable;
#[path = "flow_read.rs"]
mod read;
#[path = "flow_retention.rs"]
mod retention;
#[cfg(test)]
#[path = "flow_retention_spec.rs"]
mod retention_spec;

/// Where the writer puts what the chain produced. A port, so a slow or
/// failing store can stand in for SQLite.
pub trait FlowSink {
    /// Grant the scoped lease and return validated recovery facts atomically.
    /// On failure the previously committed scope and lease must be preserved.
    fn acquire(&mut self, scope: &str, now: u64) -> crate::Recovery;
    /// Establish the one instrument and Settings identity allowed in this run file.
    fn claim_scope(&mut self, scope: &str) -> Result<(), StoreError>;
    /// Read recovery facts while this writer exclusively holds the scoped lease.
    fn recovery(&self, now: u64) -> Result<(Option<OpenState>, LedgerStart), StoreError>;
    /// Commit an opening, close or heartbeat with its slot change.
    fn transition(
        &mut self,
        scope: &str,
        record: Option<&FlowRecord>,
        state: Option<&OpenState>,
    ) -> Result<(), StoreError>;
    /// Acquire or cleanly release durable Shadow authority.
    fn lease(&mut self, dirty: bool) -> Result<(), StoreError>;
    /// Keeps one record.
    ///
    /// # Errors
    /// When the record could not be kept; it is then lost and counted.
    fn append(&mut self, record: &FlowRecord) -> Result<(), StoreError>;
    /// Keeps the open position, or empties the slot once it closed.
    ///
    /// # Errors
    /// When the slot could not be written.
    fn position(&mut self, state: Option<&OpenState>) -> Result<(), StoreError>;
}

/// One stored row, as text.
#[derive(Clone, Debug, PartialEq)]
pub struct FlowRow {
    pub at_us: u64,
    /// `candidate`, `resolved`, `trade` or `resumed`.
    pub kind: String,
    pub source: String,
    pub side: String,
    pub verdict: String,
    /// Vetoing rules, comma separated, in table order.
    pub rules: String,
    pub settings_fingerprint: u64,
    /// The numbers of the record as `key=value` pairs.
    pub detail: String,
}

/// The chain log in SQLite.
pub struct SqliteFlowLog {
    connection: Connection,
    slot: SqlitePositionStore,
    retention: Option<v2_measurement_storage::Retention>,
    suspended: Option<String>,
    settings_fingerprint: u64,
}

fn database(error: rusqlite::Error) -> StoreError {
    StoreError::Database(error.to_string())
}

impl From<rusqlite::Error> for StoreError {
    fn from(error: rusqlite::Error) -> Self {
        database(error)
    }
}

impl SqliteFlowLog {
    /// The log in the SQLite file at `path`, created when missing; rows
    /// are stamped with `settings_fingerprint`.
    ///
    /// # Errors
    /// When SQLite cannot open the file or create a table.
    pub fn open(path: &std::path::Path, settings_fingerprint: u64) -> Result<Self, StoreError> {
        let open = || Connection::open(path).map_err(database);
        Self::over(open()?, open()?, settings_fingerprint)
    }

    fn writable(&self) -> Result<(), StoreError> {
        match &self.suspended {
            Some(reason) => Err(StoreError::Database(reason.clone())),
            None => Ok(()),
        }
    }
    /// Returns the immutable run scope. Nonempty legacy files cannot establish recovery authority.
    pub fn recovery_scope(&self) -> Result<Option<String>, StoreError> {
        if let Some(reason) = &self.suspended {
            return Err(StoreError::Database(reason.clone()));
        }
        let key = self
            .connection
            .query_row(
                "SELECT identity FROM entry_flow_scope WHERE slot=1",
                [],
                |row| row.get(0),
            )
            .optional()
            .map_err(database)?;
        if key.is_none() {
            let history: bool = self.connection.query_row(
                "SELECT EXISTS(SELECT 1 FROM entry_flow_record) OR EXISTS(SELECT 1 FROM entry_flow_ledger)",
                [], |row| row.get(0)).map_err(database)?;
            if history || self.open_position()?.is_some() {
                return Err(StoreError::Database(
                    "legacy Shadow history has no verified scope".into(),
                ));
            }
        }
        Ok(key)
    }

    /// The position a previous process left open, if any.
    ///
    /// # Errors
    /// When SQLite fails or the slot holds something this store did not write.
    pub fn open_position(&self) -> Result<Option<OpenState>, StoreError> {
        self.slot.load()
    }

    /// The limit ledger as of `now_us`: the closes to replay, or why the
    /// kept ledger cannot be trusted.
    ///
    /// # Errors
    /// When SQLite fails.
    pub fn ledger(&self, now_us: u64) -> Result<LedgerStart, StoreError> {
        flow_ledger::load(&self.connection, self.settings_fingerprint, now_us)
    }
}

impl FlowSink for SqliteFlowLog {
    fn acquire(&mut self, scope: &str, now: u64) -> crate::Recovery {
        self.writable()?;
        durable::acquire(&mut self.connection, self.settings_fingerprint, scope, now)
    }

    fn claim_scope(&mut self, scope: &str) -> Result<(), StoreError> {
        match self.recovery_scope()? {
            Some(key) if key == scope => Ok(()),
            Some(_) => Err(StoreError::Database(
                "Shadow run belongs to a different scope".into(),
            )),
            None => self
                .connection
                .execute(
                    "INSERT INTO entry_flow_scope(slot, identity) VALUES(1, ?1)",
                    [scope],
                )
                .map(|_| ())
                .map_err(database),
        }
    }

    fn append(&mut self, record: &FlowRecord) -> Result<(), StoreError> {
        self.writable()?;
        let fingerprint = self.settings_fingerprint;
        if let Some(policy) = &self.retention {
            if matches!(record, FlowRecord::Candidate(c) if c.settings_fingerprint != fingerprint) {
                return Err(StoreError::Database(
                    "foreign Shadow sample Settings".into(),
                ));
            }
            return policy.sample(&mut self.connection, |tx| {
                append_record(tx, fingerprint, record)
            });
        }
        let tx = self.connection.transaction()?;
        append_record(&tx, fingerprint, record)?;
        Ok(tx.commit()?)
    }

    fn recovery(&self, now: u64) -> Result<(Option<OpenState>, LedgerStart), StoreError> {
        Ok((self.open_position()?, self.ledger(now)?))
    }

    fn transition(
        &mut self,
        scope: &str,
        record: Option<&FlowRecord>,
        state: Option<&OpenState>,
    ) -> Result<(), StoreError> {
        self.writable()?;
        durable::transition(
            &mut self.connection,
            self.settings_fingerprint,
            scope,
            record,
            state,
        )
    }

    fn lease(&mut self, dirty: bool) -> Result<(), StoreError> {
        self.writable()?;
        durable::lease(&self.connection, dirty)
    }

    fn position(&mut self, state: Option<&OpenState>) -> Result<(), StoreError> {
        use v2_execution_port::PositionStore;
        self.writable()?;
        match state {
            Some(state) => self
                .slot
                .save(state)
                .map_err(|error| StoreError::Database(error.to_owned())),
            None => self.slot.clear(),
        }
    }
}
fn append_record(
    connection: &Connection,
    settings_fingerprint: u64,
    record: &FlowRecord,
) -> Result<(), StoreError> {
    let (at_us, kind, source, side, verdict, rules, detail) = match record {
        FlowRecord::Candidate(candidate) => rows::candidate(candidate),
        FlowRecord::Resolved(resolved) => rows::resolved(resolved),
        FlowRecord::Passive(resolved) => rows::passive(resolved),
        FlowRecord::Trade(report) => rows::trade(report),
        FlowRecord::Resumed(resumed) => rows::resumed(resumed),
        FlowRecord::Followed(done) => crate::flow_followup_row::followup(done),
        FlowRecord::Supervised(record) => crate::flow_supervisor_row::supervised(record),
        FlowRecord::Exposure(change) => crate::flow_exposure_row::exposure(change),
    };
    if let FlowRecord::Trade(report) = record {
        let close = LedgerClose::of(report);
        flow_ledger::append(connection, settings_fingerprint, &close)?;
    }
    let fingerprint = settings_fingerprint.to_string();
    connection
            .execute(
                "INSERT INTO entry_flow_record
                 (at_us, kind, source, side, verdict, rules, settings_fingerprint, detail, observed_us)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                params![
                    i64::try_from(at_us).map_err(|_| StoreError::Database("invalid opening time".into()))?,
                    kind,
                    source,
                    side,
                    verdict,
                    rules,
                    fingerprint,
                    detail,
                    i64::try_from(record.observed_at_us()).map_err(|_| StoreError::Database("invalid observation time".into()))?
                ],
            )
            .map(|_| ())
            .map_err(database)
}
