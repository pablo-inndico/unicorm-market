//! Bounded rollback-journal storage and report snapshots for one measurement run.
use rusqlite::{Connection, Error, Result, TransactionBehavior};
use std::path::{Path, PathBuf};
use v2_operation_settings::{OperationCandidate, RetentionSettings, SharedOperationSnapshot};

mod budget;
mod report;
pub use budget::metadata_file_limit;
pub use report::{
    MAX_REPORT_ROWS, PinnedRead, ReportCoverage, ReportPage, complete_rows, read_only,
};
#[cfg(test)]
mod budget_spec;

/// The two independently budgeted databases in a run.
#[derive(Clone, Copy, Eq, PartialEq)]
pub enum Lane {
    Direction,
    Shadow,
}

impl Lane {
    fn table(self) -> &'static str {
        match self {
            Self::Direction => "direction_measurement",
            Self::Shadow => "entry_flow_record",
        }
    }
    fn time(self) -> &'static str {
        match self {
            Self::Direction => "instant_us",
            Self::Shadow => "observed_us",
        }
    }
    fn index(self) -> &'static str {
        match self {
            Self::Direction => "direction_time",
            Self::Shadow => "flow_observed",
        }
    }
}

fn invalid(reason: impl Into<String>) -> Error {
    Error::InvalidParameterName(reason.into())
}

/// Writer policy. Install the file limits before initializing a file's schema.
pub struct Retention {
    limits: RetentionSettings,
    lane: Lane,
    path: Option<PathBuf>,
    hard_pages: u64,
}

fn set_pages(db: &Connection, limit: u64) -> Result<()> {
    if limit == 0 {
        return Err(invalid("run budget below one page"));
    }
    let actual: u64 = db.query_row(&format!("PRAGMA max_page_count={limit}"), [], |r| r.get(0))?;
    if actual != limit {
        return Err(invalid("database exceeds page budget"));
    }
    Ok(())
}

impl Retention {
    /// Inspect existing named files before opening a writer or migrating its schema.
    pub fn preflight(path: &Path, settings: &SharedOperationSnapshot, lane: Lane) -> Result<()> {
        budget::inspect(path, lane, settings.retention.run_bytes)?;
        report::reject_wal_header(path, true)
    }

    /// Bound an already opened connection before publishing. The other writer
    /// has a disjoint main-file and journal allocation.
    pub fn install(
        db: &Connection,
        settings: &SharedOperationSnapshot,
        lane: Lane,
    ) -> Result<Self> {
        Self::with_limits(db, settings.retention, lane)
    }

    /// Reinstall connection-local ceilings when a legacy writer opens a file
    /// previously bound by the runtime. Read-only inspection never calls this.
    pub fn restore(db: &Connection, lane: Lane) -> Result<Option<Self>> {
        Self::saved_limits(db)?
            .map(|limits| Self::with_limits(db, limits, lane))
            .transpose()
    }

    fn saved_limits(db: &Connection) -> Result<Option<RetentionSettings>> {
        let saved: bool = db.query_row(
            "SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE type='table' AND name='measurement_budget')", [], |r| r.get(0))?;
        if !saved {
            return Ok(None);
        }
        let limits = db.query_row(
            "SELECT bytes, window_us, report_rows FROM measurement_budget
            JOIN measurement_retention USING(slot) WHERE slot=1",
            [],
            |r| {
                Ok(RetentionSettings {
                    run_bytes: r.get(0)?,
                    window_us: r.get(1)?,
                    report_rows: r.get(2)?,
                })
            },
        )?;
        OperationCandidate {
            retention: limits,
            ..Default::default()
        }
        .validate()
        .map_err(|e| invalid(format!("invalid saved retention policy: {e:?}")))?;
        Ok(Some(limits))
    }

    fn with_limits(db: &Connection, limits: RetentionSettings, lane: Lane) -> Result<Self> {
        let path = db.path().filter(|p| !p.is_empty()).map(PathBuf::from);
        if let Some(path) = &path {
            budget::inspect(path, lane, limits.run_bytes)?;
            report::reject_wal_header(path, true)?;
            if lane == Lane::Direction {
                budget::reserve_space(path, limits.run_bytes)?;
            }
        }
        let mode: String = db.pragma_query_value(None, "journal_mode", |r| r.get(0))?;
        if mode != "delete" && !(path.is_none() && mode == "memory") {
            return Err(invalid("unbudgeted journal mode"));
        }
        let size: u64 = db.pragma_query_value(None, "page_size", |r| r.get(0))?;
        let hard_pages = lane.main_bytes(limits.run_bytes) / size;
        set_pages(db, hard_pages)?;
        db.execute_batch("PRAGMA cache_spill=OFF; PRAGMA temp_store=MEMORY;")?;
        Ok(Self {
            limits,
            lane,
            path,
            hard_pages,
        })
    }

    /// Reserve recovery pages before creating optional tables and indexes.
    /// Reopening an initialized store allows its already committed authority pages.
    pub fn begin_schema(&self, db: &Connection) -> Result<()> {
        match Self::saved_limits(db)? {
            Some(saved) if saved != self.limits => {
                Err(invalid("run retention policy differs from saved policy"))
            }
            Some(_) => Ok(()),
            None if self.lane == Lane::Shadow => {
                if let Some(path) = &self.path {
                    budget::reserve_space(path, self.limits.run_bytes)?;
                }
                set_pages(db, self.hard_pages / 2)
            }
            None => Ok(()),
        }
    }

    /// Restore the authoritative ceiling after bounded initialization.
    pub fn finish_schema(&self, db: &Connection) -> Result<()> {
        set_pages(db, self.hard_pages)
    }

    /// Creates indexed report access and one persistent coverage row, including
    /// for writable logs constructed without a runtime policy.
    pub fn schema(db: &Connection, lane: Lane) -> Result<()> {
        db.execute_batch(&format!(
            "CREATE INDEX IF NOT EXISTS {} ON {}({});
            CREATE TABLE IF NOT EXISTS measurement_retention(
            slot INTEGER PRIMARY KEY CHECK(slot=1), floor_us INTEGER NOT NULL,
            first_pruned_us INTEGER, window_us INTEGER, report_rows INTEGER NOT NULL);
            INSERT OR IGNORE INTO measurement_retention VALUES(1,0,NULL,NULL,{});",
            lane.index(),
            lane.table(),
            lane.time(),
            MAX_REPORT_ROWS
        ))
    }

    /// Install bounded expiry in the same transaction as each append, including
    /// authoritative closes. Only derived sample rows are eligible for deletion.
    pub fn configure(&self, db: &Connection) -> Result<()> {
        let lane = self.lane;
        let (table, time, index) = (lane.table(), lane.time(), lane.index());
        let tx = db.unchecked_transaction()?;
        tx.execute("CREATE TABLE IF NOT EXISTS measurement_budget(slot INTEGER PRIMARY KEY CHECK(slot=1), bytes INTEGER NOT NULL)", [])?;
        tx.execute(
            "INSERT OR REPLACE INTO measurement_budget(slot,bytes) VALUES(1,?1)",
            [self.limits.run_bytes],
        )?;
        tx.execute(
            "UPDATE measurement_retention SET window_us=?1, report_rows=?2 WHERE slot=1",
            (self.limits.window_us, self.limits.report_rows),
        )?;
        let oldest = format!(
            "(SELECT {time} FROM {table} INDEXED BY {index}
            WHERE {time} IS NOT NULL ORDER BY {time} LIMIT 1)"
        );
        tx.execute_batch(&format!("CREATE TRIGGER IF NOT EXISTS expire_before_insert BEFORE INSERT ON {table} BEGIN
            UPDATE measurement_retention SET floor_us=max(floor_us, NEW.{time}-window_us) WHERE slot=1;
            UPDATE measurement_retention SET first_pruned_us={oldest} WHERE slot=1 AND {oldest}<floor_us
                AND (first_pruned_us IS NULL OR {oldest}<first_pruned_us);
            DELETE FROM {table} WHERE id IN (SELECT id FROM {table} INDEXED BY {index}
                WHERE {time}<(SELECT floor_us FROM measurement_retention WHERE slot=1) ORDER BY {time} LIMIT 64);
            END;
            CREATE TRIGGER IF NOT EXISTS expire_late_sample AFTER INSERT ON {table}
            WHEN NEW.{time}<(SELECT floor_us FROM measurement_retention WHERE slot=1) BEGIN
            UPDATE measurement_retention SET first_pruned_us=min(coalesce(first_pruned_us,NEW.{time}), NEW.{time}) WHERE slot=1;
            DELETE FROM {table} WHERE id=NEW.id;
            END;"))?;
        tx.commit()
    }

    /// Run a best-effort append under a smaller Shadow ceiling, restoring the
    /// authority ceiling after success, rollback, or SQLITE_FULL.
    pub fn sample<T, E>(
        &self,
        db: &mut Connection,
        write: impl FnOnce(&Connection) -> std::result::Result<T, E>,
    ) -> std::result::Result<T, E>
    where
        E: From<Error>,
    {
        if let Some(path) = &self.path {
            budget::inspect(path, self.lane, self.limits.run_bytes)?;
            budget::reserve_space(path, self.limits.run_bytes)?;
        }
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let result = (|| {
            if self.lane == Lane::Shadow {
                set_pages(&tx, self.hard_pages / 2)?;
            }
            let value = write(&tx)?;
            tx.commit()?;
            Ok(value)
        })();
        if self.lane == Lane::Shadow {
            set_pages(db, self.hard_pages)?;
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sqlite_rejects_growth_beyond_the_installed_cap() {
        let db = Connection::open_in_memory().unwrap();
        let settings =
            v2_operation_settings::OperationCandidate::parse("retention.run_bytes = 2097152")
                .unwrap()
                .accept(1)
                .unwrap();
        Retention::install(&db, &settings, Lane::Direction).unwrap();
        db.execute("CREATE TABLE stress(data BLOB)", []).unwrap();
        assert!(
            db.execute("INSERT INTO stress VALUES(zeroblob(2097152))", [])
                .is_err()
        );
    }
}
