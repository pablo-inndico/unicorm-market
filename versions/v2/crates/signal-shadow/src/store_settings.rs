//! Persisted revisions of the operation settings (adapter). Every distinct
//! set of values gets one revision and keeps its full text, so a candidate
//! row names the exact parameters it was decided with.
use crate::CandidateStore;
use rusqlite::{Connection, OptionalExtension, params};
use v2_operation_settings::OperationCandidate;
use v2_runtime_core::UnixMicros;

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS signal_operation_settings (
  revision INTEGER PRIMARY KEY, fingerprint TEXT NOT NULL UNIQUE, body TEXT NOT NULL,
  first_used_us INTEGER NOT NULL);
";

pub(crate) fn upgrade(connection: &Connection) -> rusqlite::Result<()> {
    connection.execute_batch(SCHEMA)
}

impl CandidateStore {
    /// The revision of these values: the one they already have in this
    /// file, or the next one. Revisions start at 1 and are never reused.
    pub fn settings_revision(
        &self,
        candidate: &OperationCandidate,
        now_us: UnixMicros,
    ) -> rusqlite::Result<u64> {
        let fingerprint = format!("{:016x}", candidate.fingerprint());
        let known: Option<i64> = self
            .connection
            .query_row(
                "SELECT revision FROM signal_operation_settings WHERE fingerprint = ?1",
                params![fingerprint],
                |row| row.get(0),
            )
            .optional()?;
        if let Some(revision) = known {
            return Ok(revision as u64);
        }
        self.connection.execute(
            "INSERT INTO signal_operation_settings (fingerprint, body, first_used_us)
             VALUES (?1, ?2, ?3)",
            params![fingerprint, candidate.render(), now_us as i64],
        )?;
        Ok(self.connection.last_insert_rowid() as u64)
    }
}
