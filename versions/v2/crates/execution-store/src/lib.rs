//! SQLite adapter behind the execution port's `PositionStore`: the open
//! simulated position survives a stop of the process and is read back on
//! start. One slot, one record; a record that is corrupt or was written by
//! something else is refused with its reason, never read as a position.
use rusqlite::{Connection, OptionalExtension};
use v2_execution_port::PositionStore;
use v2_risk_simulation::OpenState;

mod flow_exposure_row;
mod flow_followup_row;
#[cfg(test)]
mod flow_followup_spec;
mod flow_ledger;
#[cfg(test)]
mod flow_ledger_spec;
mod flow_log;
#[cfg(test)]
mod flow_log_spec;
mod flow_rows;
mod flow_supervisor_row;
mod flow_writer;
#[cfg(test)]
mod flow_writer_spec;
mod record;
#[cfg(test)]
mod resume_spec;
#[cfg(test)]
mod store_spec;

pub use flow_log::{FlowRow, FlowSink, SqliteFlowLog};
pub use flow_writer::{FlowCounters, FlowMessage, FlowWriter, Recovery, spawn};
pub use record::RecordError;

/// Why the store could not answer.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum StoreError {
    /// SQLite refused the operation; the text is its own message.
    Database(String),
    /// A record is there but is not a position this store wrote.
    Record(RecordError),
}

/// The single slot holding the open position.
pub struct SqlitePositionStore {
    connection: Connection,
}

fn database(error: rusqlite::Error) -> StoreError {
    StoreError::Database(error.to_string())
}

impl SqlitePositionStore {
    /// A store over `connection`, creating its table when missing.
    pub fn new(connection: Connection) -> Result<Self, StoreError> {
        connection
            .execute(
                "CREATE TABLE IF NOT EXISTS execution_open_position (
                   slot INTEGER PRIMARY KEY CHECK (slot = 1), record TEXT NOT NULL)",
                [],
            )
            .map_err(database)?;
        Ok(Self { connection })
    }

    /// The position a previous process left open, if any.
    pub fn load(&self) -> Result<Option<OpenState>, StoreError> {
        let text: Option<String> = self
            .connection
            .query_row(
                "SELECT record FROM execution_open_position WHERE slot = 1",
                [],
                |row| row.get(0),
            )
            .optional()
            .map_err(database)?;
        text.map(|text| record::decode(&text).map_err(StoreError::Record))
            .transpose()
    }
}

impl SqlitePositionStore {
    /// Empties the slot once the position is closed.
    pub fn clear(&mut self) -> Result<(), StoreError> {
        self.connection
            .execute("DELETE FROM execution_open_position", [])
            .map(|_| ())
            .map_err(database)
    }
}

impl PositionStore for SqlitePositionStore {
    fn save(&mut self, state: &OpenState) -> Result<(), &'static str> {
        self.connection
            .execute(
                "INSERT OR REPLACE INTO execution_open_position (slot, record) VALUES (1, ?1)",
                [record::encode(state)],
            )
            .map(|_| ())
            .map_err(|_| "the open position could not be written")
    }
}
