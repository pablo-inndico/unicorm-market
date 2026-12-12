//! SQLite log of the simulation chain: every candidate, its verdict with
//! the vetoing rules, every resolved path and every closed trade, each
//! row stamped with the fingerprint of the settings in force. It shares
//! its file with the open-position slot, so one writer keeps both.
use rusqlite::{Connection, OpenFlags, params};
use v2_entry_flow::{FlowRecord, LedgerClose, LedgerStart};
use v2_risk_simulation::OpenState;

use crate::{SqlitePositionStore, StoreError, flow_ledger, flow_rows as rows};

/// Where the writer puts what the chain produced. A port, so a slow or
/// failing store can stand in for SQLite.
pub trait FlowSink {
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
    settings_fingerprint: u64,
}

fn database(error: rusqlite::Error) -> StoreError {
    StoreError::Database(error.to_string())
}

/// Rows one step of a read takes before it releases the file.
const READ_STEP: i64 = 1_000;

/// Every row behind `connection`, oldest first, one short statement per
/// step.
fn rows_of(connection: &Connection) -> Result<Vec<FlowRow>, StoreError> {
    let mut step = connection
        .prepare(
            "SELECT id, at_us, kind, source, side, verdict, rules, settings_fingerprint, detail
             FROM entry_flow_record WHERE id > ?1 ORDER BY id LIMIT ?2",
        )
        .map_err(database)?;
    let (mut all, mut last) = (Vec::new(), 0_i64);
    loop {
        let read = step
            .query_map([last, READ_STEP], |row| {
                let fingerprint: String = row.get(7)?;
                let flow = FlowRow {
                    at_us: row.get::<_, i64>(1)?.cast_unsigned(),
                    kind: row.get(2)?,
                    source: row.get(3)?,
                    side: row.get(4)?,
                    verdict: row.get(5)?,
                    rules: row.get(6)?,
                    settings_fingerprint: fingerprint.parse().unwrap_or_default(),
                    detail: row.get(8)?,
                };
                Ok((row.get::<_, i64>(0)?, flow))
            })
            .map_err(database)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(database)?;
        let Some((newest, _)) = read.last() else {
            return Ok(all);
        };
        last = *newest;
        all.extend(read.into_iter().map(|(_, flow)| flow));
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

    /// The log over two connections to the same database.
    ///
    /// # Errors
    /// When SQLite refuses to create a table.
    pub fn over(
        connection: Connection,
        slot: Connection,
        settings_fingerprint: u64,
    ) -> Result<Self, StoreError> {
        connection
            .execute(
                "CREATE TABLE IF NOT EXISTS entry_flow_record (
                   id INTEGER PRIMARY KEY AUTOINCREMENT, at_us INTEGER NOT NULL,
                   kind TEXT NOT NULL, source TEXT NOT NULL, side TEXT NOT NULL,
                   verdict TEXT NOT NULL, rules TEXT NOT NULL,
                   settings_fingerprint TEXT NOT NULL, detail TEXT NOT NULL)",
                [],
            )
            .map_err(database)?;
        flow_ledger::create(&connection)?;
        Ok(Self {
            connection,
            slot: SqlitePositionStore::new(slot)?,
            settings_fingerprint,
        })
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

    /// Every row of the chain log in the SQLite file at `path`, read
    /// through a read-only connection that creates and writes nothing, in
    /// short steps, so a run in progress can be read beside its writer.
    ///
    /// # Errors
    /// When the file is missing or SQLite fails.
    pub fn read_rows(path: &std::path::Path) -> Result<Vec<FlowRow>, StoreError> {
        let flags = OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX;
        rows_of(&Connection::open_with_flags(path, flags).map_err(database)?)
    }

    /// Every row, in the order it was written.
    ///
    /// # Errors
    /// When SQLite fails.
    pub fn rows(&self) -> Result<Vec<FlowRow>, StoreError> {
        rows_of(&self.connection)
    }
}

impl FlowSink for SqliteFlowLog {
    fn append(&mut self, record: &FlowRecord) -> Result<(), StoreError> {
        let (at_us, kind, source, side, verdict, rules, detail) = match record {
            FlowRecord::Candidate(candidate) => rows::candidate(candidate),
            FlowRecord::Resolved(resolved) => rows::resolved(resolved),
            FlowRecord::Passive(resolved) => rows::passive(resolved),
            FlowRecord::Trade(report) => rows::trade(report),
            FlowRecord::Resumed(resumed) => rows::resumed(resumed),
        };
        if let FlowRecord::Trade(report) = record {
            let close = LedgerClose::of(report);
            flow_ledger::append(&self.connection, self.settings_fingerprint, &close)?;
        }
        let fingerprint = self.settings_fingerprint.to_string();
        self.connection
            .execute(
                "INSERT INTO entry_flow_record
                 (at_us, kind, source, side, verdict, rules, settings_fingerprint, detail)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                params![
                    at_us.cast_signed(),
                    kind,
                    source,
                    side,
                    verdict,
                    rules,
                    fingerprint,
                    detail
                ],
            )
            .map(|_| ())
            .map_err(database)
    }

    fn position(&mut self, state: Option<&OpenState>) -> Result<(), StoreError> {
        use v2_execution_port::PositionStore;
        match state {
            Some(state) => self
                .slot
                .save(state)
                .map_err(|error| StoreError::Database(error.to_owned())),
            None => self.slot.clear(),
        }
    }
}
