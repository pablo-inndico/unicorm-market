//! SQLite adapter for the direction measurement log, and the writer that
//! fills it off the decision path. MEASUREMENT ONLY.
//!
//! One row per measurement record: the three values of the decision log
//! the scoreboard reads (instant, reference price, side) as columns, and
//! the whole plain record as sealed text. A record that is corrupt or was
//! written by something else is refused with its reason.
use rusqlite::{Connection, OpenFlags};
use v2_direction_host::{LogRecord, ScoreTables, score_tables};
use v2_entry_signals::{Direction, PricePoint, RecordedDecision, Scorecard, score};
use v2_operation_settings::OperationSnapshot;

mod codec;
#[cfg(test)]
mod store_spec;
mod writer;
#[cfg(test)]
mod writer_spec;

pub use codec::RecordError;
pub use writer::{Writer, WriterCounters, spawn};

/// Why the store could not answer.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum StoreError {
    /// SQLite refused the operation; the text is its own message.
    Database(String),
    /// A row is there but is not a record this store wrote.
    Record(RecordError),
}

/// Where the writer puts records. A port, so a slow or failing store can
/// stand in for SQLite.
pub trait LogSink {
    /// Keeps one record.
    ///
    /// # Errors
    /// When the record could not be kept; it is then lost and counted.
    fn append(&mut self, record: &LogRecord) -> Result<(), StoreError>;
}

/// Rows one step of `records` reads before it releases the file.
const READ_STEP: i64 = 1_000;

/// The measurement log in SQLite.
pub struct SqliteDirectionLog {
    connection: Connection,
}

fn database(error: rusqlite::Error) -> StoreError {
    StoreError::Database(error.to_string())
}

const fn side_word(side: Option<Direction>) -> Option<&'static str> {
    match side {
        Some(Direction::Up) => Some("up"),
        Some(Direction::Down) => Some("down"),
        None => None,
    }
}

impl SqliteDirectionLog {
    /// A log over `connection`, creating its table when missing.
    ///
    /// # Errors
    /// When SQLite refuses to create the table.
    pub fn new(connection: Connection) -> Result<Self, StoreError> {
        connection
            .execute(
                "CREATE TABLE IF NOT EXISTS direction_measurement (
                   id INTEGER PRIMARY KEY AUTOINCREMENT, instant_us INTEGER NOT NULL,
                   reference_price REAL, side TEXT, record TEXT NOT NULL)",
                [],
            )
            .map_err(database)?;
        Ok(Self { connection })
    }

    /// The log in the SQLite file at `path`, created when missing.
    ///
    /// # Errors
    /// When SQLite cannot open the file or create the table.
    pub fn open(path: &std::path::Path) -> Result<Self, StoreError> {
        Self::new(Connection::open(path).map_err(database)?)
    }

    /// The log in the SQLite file at `path`, opened read-only: nothing is
    /// created or written, so a run in progress can be read beside its
    /// writer. `records` reads in short steps and releases the file
    /// between them.
    ///
    /// # Errors
    /// When the file is missing or SQLite cannot open it.
    pub fn read_only(path: &std::path::Path) -> Result<Self, StoreError> {
        let flags = OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX;
        let connection = Connection::open_with_flags(path, flags).map_err(database)?;
        Ok(Self { connection })
    }

    /// Every record, in the order it was written.
    ///
    /// # Errors
    /// When SQLite fails or a row is not a record this store wrote.
    pub fn records(&self) -> Result<Vec<LogRecord>, StoreError> {
        let mut step = self
            .connection
            .prepare(
                "SELECT id, record FROM direction_measurement WHERE id > ?1
                 ORDER BY id LIMIT ?2",
            )
            .map_err(database)?;
        let (mut records, mut last) = (Vec::new(), 0_i64);
        // One short statement per step: the file is released in between.
        loop {
            let texts = step
                .query_map([last, READ_STEP], |row| Ok((row.get(0)?, row.get(1)?)))
                .map_err(database)?
                .collect::<Result<Vec<(i64, String)>, _>>()
                .map_err(database)?;
            let Some((newest, _)) = texts.last() else {
                break;
            };
            last = *newest;
            for (_, text) in &texts {
                records.push(codec::decode(text).map_err(StoreError::Record)?);
            }
        }
        Ok(records)
    }

    /// The decision log: one line per record that has a reference price.
    ///
    /// # Errors
    /// When SQLite fails.
    pub fn decisions(&self) -> Result<Vec<RecordedDecision>, StoreError> {
        let mut rows = self
            .connection
            .prepare(
                "SELECT instant_us, reference_price, side FROM direction_measurement
                 WHERE reference_price IS NOT NULL ORDER BY instant_us, id",
            )
            .map_err(database)?;
        let lines = rows
            .query_map([], |row| {
                let side: Option<String> = row.get(2)?;
                Ok(RecordedDecision {
                    at_us: row.get::<_, i64>(0)?.cast_unsigned(),
                    reference_price: row.get(1)?,
                    side: match side.as_deref() {
                        Some("up") => Some(Direction::Up),
                        Some("down") => Some(Direction::Down),
                        _ => None,
                    },
                })
            })
            .map_err(database)?;
        lines.collect::<Result<_, _>>().map_err(database)
    }

    /// The scoreboard of the fused call over the persisted log: every
    /// decision scored against the reference prices recorded after it.
    ///
    /// # Errors
    /// When SQLite fails.
    pub fn scoreboard(&self, settings: &OperationSnapshot) -> Result<Scorecard, StoreError> {
        let decisions = self.decisions()?;
        let point = |line: &RecordedDecision| PricePoint {
            at_us: line.at_us,
            price: line.reference_price,
        };
        let path: Vec<PricePoint> = decisions.iter().map(point).collect();
        Ok(score(&decisions, &path, settings))
    }
}

impl SqliteDirectionLog {
    /// The tables of the scoreboard over the persisted log: by share
    /// band, by state of the move and by family.
    ///
    /// # Errors
    /// When SQLite fails or a row cannot be read back.
    pub fn tables(&self, settings: &OperationSnapshot) -> Result<ScoreTables, StoreError> {
        Ok(score_tables(&self.records()?, settings))
    }
}

impl LogSink for SqliteDirectionLog {
    fn append(&mut self, record: &LogRecord) -> Result<(), StoreError> {
        let text = codec::encode(record);
        self.connection
            .execute(
                "INSERT INTO direction_measurement (instant_us, reference_price, side, record)
                 VALUES (?1, ?2, ?3, ?4)",
                rusqlite::params![
                    record.instant_us.cast_signed(),
                    record.reference_price,
                    side_word(record.side),
                    text
                ],
            )
            .map(|_| ())
            .map_err(database)
    }
}
