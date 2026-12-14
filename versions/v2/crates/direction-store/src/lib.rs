//! SQLite adapter for the direction measurement log, and the writer that
//! fills it off the decision path. MEASUREMENT ONLY.
//!
//! One row per measurement record: the three values of the decision log
//! the scoreboard reads (instant, reference price, side) as columns, and
//! the whole plain record as sealed text. A record that is corrupt or was
//! written by something else is refused with its reason.
use rusqlite::Connection;
use v2_measurement_storage::{Lane, Retention};
mod report;
#[cfg(test)]
mod retention_spec;
pub use report::DirectionReport;
use v2_direction_host::{LogRecord, ScoreTables, score_tables};
use v2_entry_signals::{Direction, PricePoint, RecordedDecision, Scorecard, score};
pub use v2_measurement_storage::{ReportCoverage, ReportPage, metadata_file_limit};
use v2_operation_settings::OperationSnapshot;

mod codec;
mod pressure_codec;
#[cfg(test)]
mod store_spec;
mod writer;
#[cfg(test)]
mod writer_spec;

pub use codec::RecordError;

/// One stored record decoded, for offline readers that page the table
/// themselves (`conviction-fit`).
pub fn decode_record(stored: &str) -> Result<LogRecord, RecordError> {
    codec::decode(stored)
}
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

    /// Keep the record under its immutable post-accept scope.
    fn append_scoped(
        &mut self,
        record: &LogRecord,
        _scope: Option<&str>,
    ) -> Result<(), StoreError> {
        self.append(record)
    }
}

impl From<rusqlite::Error> for StoreError {
    fn from(e: rusqlite::Error) -> Self {
        database(e)
    }
}

/// The measurement log in SQLite.
pub struct SqliteDirectionLog {
    connection: Connection,
    suspended: Option<String>,
    retention: Option<v2_measurement_storage::Retention>,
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
        let retention = Retention::restore(&connection, Lane::Direction)?;
        Self::initialize(connection, retention, false)
    }

    fn initialize(
        connection: Connection,
        retention: Option<Retention>,
        configure: bool,
    ) -> Result<Self, StoreError> {
        if configure && let Some(policy) = &retention {
            policy.begin_schema(&connection)?;
        }
        connection
            .execute(
                "CREATE TABLE IF NOT EXISTS direction_measurement (
                   id INTEGER PRIMARY KEY AUTOINCREMENT, instant_us INTEGER NOT NULL,
                   reference_price REAL, side TEXT, record TEXT NOT NULL)",
                [],
            )
            .map_err(database)?;
        let has_scope: bool = connection.query_row(
            "SELECT EXISTS(SELECT 1 FROM pragma_table_info('direction_measurement') WHERE name='scope')",
            [], |r| r.get(0)).map_err(database)?;
        if !has_scope {
            connection
                .execute(
                    "ALTER TABLE direction_measurement ADD COLUMN scope TEXT",
                    [],
                )
                .map_err(database)?;
        }
        Retention::schema(&connection, Lane::Direction)?;
        if configure && let Some(policy) = &retention {
            policy.configure(&connection)?;
        }
        Ok(Self {
            connection,
            retention,
            suspended: None,
        })
    }

    /// The log in the SQLite file at `path`, created when missing.
    ///
    /// # Errors
    /// When SQLite cannot open the file or create the table.
    pub fn open(path: &std::path::Path) -> Result<Self, StoreError> {
        Self::new(Connection::open(path).map_err(database)?)
    }

    /// Apply physical limits before schema creation or migration.
    pub fn open_bounded(
        path: &std::path::Path,
        settings: &v2_operation_settings::SharedOperationSnapshot,
    ) -> Result<Self, StoreError> {
        Retention::preflight(path, settings, Lane::Direction)?;
        let connection = Connection::open(path)?;
        let policy = Retention::install(&connection, settings, Lane::Direction)?;
        Self::initialize(connection, Some(policy), true)
    }

    /// Open a report connection without creating or migrating any file.
    pub fn read_only(path: &std::path::Path) -> Result<Self, StoreError> {
        let connection = v2_measurement_storage::read_only(path)?;
        Ok(Self {
            connection,
            retention: None,
            suspended: None,
        })
    }

    /// Apply limits to an existing writer. Failed installation fences further writes.
    pub fn bound(
        &mut self,
        settings: &v2_operation_settings::SharedOperationSnapshot,
    ) -> Result<(), StoreError> {
        let policy =
            Retention::install(&self.connection, settings, Lane::Direction).and_then(|policy| {
                policy.begin_schema(&self.connection)?;
                policy.configure(&self.connection)?;
                Ok(policy)
            });
        match policy {
            Ok(policy) => {
                self.retention = Some(policy);
                self.suspended = None;
                Ok(())
            }
            Err(e) => {
                self.suspended = Some(e.to_string());
                Err(database(e))
            }
        }
    }

    /// Every record in insertion order, or an explicit error above the complete-read budget.
    pub fn records(&self) -> Result<Vec<LogRecord>, StoreError> {
        v2_measurement_storage::complete_rows(
            &self.connection,
            "SELECT record FROM direction_measurement ORDER BY id LIMIT ?1",
            |r| codec::decode(&r.get::<_, String>(0)?).map_err(StoreError::Record),
        )
    }

    /// Every decision with a reference price from a bounded complete log.
    pub fn decisions(&self) -> Result<Vec<RecordedDecision>, StoreError> {
        let rows = v2_measurement_storage::complete_rows(
            &self.connection,
            "SELECT instant_us, reference_price, side FROM direction_measurement ORDER BY id LIMIT ?1",
            |row| -> rusqlite::Result<_> {
                let price: Option<f64> = row.get(1)?;
                let stamp = row.get(0)?;
                let side: Option<String> = row.get(2)?;
                Ok(price.map(|reference_price| RecordedDecision {
                    at_us: stamp,
                    reference_price,
                    side: match side.as_deref() {
                        Some("up") => Some(Direction::Up),
                        Some("down") => Some(Direction::Down),
                        _ => None,
                    },
                }))
            },
        )?;
        let mut decisions: Vec<_> = rows.into_iter().flatten().collect();
        decisions.sort_by_key(|d| d.at_us);
        Ok(decisions)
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
        self.append_scoped(record, None)
    }

    fn append_scoped(&mut self, record: &LogRecord, scope: Option<&str>) -> Result<(), StoreError> {
        if let Some(reason) = &self.suspended {
            return Err(StoreError::Database(reason.clone()));
        }
        let at = i64::try_from(record.instant_us)
            .map_err(|_| StoreError::Database("invalid observation time".into()))?;
        let text = codec::encode(record);
        let write = |db: &Connection| {
            db
            .execute(
                "INSERT INTO direction_measurement (instant_us, reference_price, side, record, scope)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                rusqlite::params![
                    at,
                    record.reference_price,
                    side_word(record.side),
                    text, scope
                ],
            )
            .map(|_| ())
            .map_err(database)
        };
        match &self.retention {
            Some(policy) => policy.sample(&mut self.connection, write),
            None => write(&self.connection),
        }
    }
}
