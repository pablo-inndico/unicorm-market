use super::*;
use rusqlite::Row;
use std::path::Path;
use v2_measurement_storage::{PinnedRead, ReportPage, complete_rows, read_only};

const COLUMNS: &str = "at_us,kind,source,side,verdict,rules,settings_fingerprint,detail";

fn decode(row: &Row<'_>, offset: usize) -> Result<FlowRow, StoreError> {
    let stored: String = row.get(offset + 6)?;
    Ok(FlowRow {
        at_us: row.get(offset)?,
        kind: row.get(offset + 1)?,
        source: row.get(offset + 2)?,
        side: row.get(offset + 3)?,
        verdict: row.get(offset + 4)?,
        rules: row.get(offset + 5)?,
        settings_fingerprint: stored
            .parse()
            .map_err(|_| StoreError::Database("invalid stored Settings fingerprint".into()))?,
        detail: row.get(offset + 7)?,
    })
}

impl SqliteFlowLog {
    /// One verified page observed by the cutoff. Hold a pinned direction reader
    /// across this call for a joint snapshot of both rollback-journal databases.
    pub fn report_page(
        path: &Path,
        scope: &str,
        fingerprint: u64,
        until: u64,
        limit: usize,
    ) -> Result<ReportPage<FlowRow>, StoreError> {
        let db = read_only(path)?;
        let pin = PinnedRead::new(&db, Lane::Shadow)?;
        let key: Option<String> = pin
            .connection()
            .query_row(
                "SELECT identity FROM entry_flow_scope WHERE slot=1",
                [],
                |r| r.get(0),
            )
            .optional()?;
        if key.as_deref() != Some(scope) {
            return Err(StoreError::Database("unverified Shadow run scope".into()));
        }
        let legacy: bool = pin.connection().query_row("SELECT EXISTS(SELECT 1 FROM entry_flow_record INDEXED BY flow_observed WHERE observed_us IS NULL)", [], |r| r.get(0))?;
        if legacy {
            return Err(StoreError::Database(
                "legacy Shadow rows lack observation times".into(),
            ));
        }
        pin.page(COLUMNS, until, limit, |r| {
            let row = decode(r, 2)?;
            if row.settings_fingerprint != fingerprint || row.at_us > r.get::<_, u64>(1)? {
                return Err(StoreError::Database(
                    "foreign Shadow record Settings or invalid observation time".into(),
                ));
            }
            Ok(row)
        })
    }

    /// Compatibility view returning minimum and maximum included IDs.
    pub fn report_rows(
        path: &Path,
        scope: &str,
        fingerprint: u64,
        until: u64,
        limit: usize,
    ) -> Result<(i64, i64, Vec<FlowRow>), StoreError> {
        let page = Self::report_page(path, scope, fingerprint, until, limit)?;
        Ok((page.coverage.first_id, page.coverage.last_id, page.rows))
    }

    /// Complete bounded legacy log, read without changing or creating a file.
    pub fn read_rows(path: &Path) -> Result<Vec<FlowRow>, StoreError> {
        rows_of(&read_only(path)?)
    }

    /// The shadow position rows (`kind=position`) of a log, oldest
    /// first, read without changing or creating a file: the journal of a
    /// finished run.
    ///
    /// # Errors
    /// Returns why the file could not be opened or read.
    pub fn read_positions(path: &Path) -> Result<Vec<FlowRow>, StoreError> {
        let db = read_only(path)?;
        let mut statement = db.prepare(&format!(
            "SELECT {COLUMNS} FROM entry_flow_record WHERE kind='position' ORDER BY id"
        ))?;
        let rows = statement.query_map([], |r| Ok(decode(r, 0)))?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row??);
        }
        Ok(out)
    }

    /// All rows in insertion order, or an error above the complete-read budget.
    pub fn rows(&self) -> Result<Vec<FlowRow>, StoreError> {
        rows_of(&self.connection)
    }
}

fn rows_of(db: &Connection) -> Result<Vec<FlowRow>, StoreError> {
    complete_rows(
        db,
        &format!("SELECT {COLUMNS} FROM entry_flow_record ORDER BY id LIMIT ?1"),
        |r| decode(r, 0),
    )
}
