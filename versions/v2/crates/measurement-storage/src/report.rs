use super::{Lane, invalid};
use rusqlite::{Connection, OpenFlags, Result, Row, Transaction, limits::Limit, types::ValueRef};
use std::{
    fs::File,
    io::{self, Read},
    path::Path,
};

/// Absolute row ceiling even for callers without a validated operation snapshot.
pub const MAX_REPORT_ROWS: usize = 16_384;
const MAX_ROW_BYTES: i32 = 128 * 1024;
const MAX_PAGE_BYTES: usize = 16 * 1024 * 1024;

// SQLite must reject a large value before materializing it, even when a
// compatibility reader borrows an existing writer connection.
struct ReadLimit<'a> {
    db: &'a Connection,
    previous: i32,
}
impl<'a> ReadLimit<'a> {
    fn install(db: &'a Connection) -> Self {
        let previous = db.limit(Limit::SQLITE_LIMIT_LENGTH);
        db.set_limit(Limit::SQLITE_LIMIT_LENGTH, previous.min(MAX_ROW_BYTES));
        Self { db, previous }
    }
}
impl Drop for ReadLimit<'_> {
    fn drop(&mut self) {
        self.db.set_limit(Limit::SQLITE_LIMIT_LENGTH, self.previous);
    }
}

pub(crate) fn reject_wal_header(path: &Path, allow_missing: bool) -> Result<()> {
    let file = match File::open(path) {
        Ok(file) => file,
        Err(e) if allow_missing && e.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(invalid(e.to_string())),
    };
    if !file
        .metadata()
        .map_err(|e| invalid(e.to_string()))?
        .is_file()
    {
        return Err(invalid("expected database file"));
    }
    let mut header = Vec::with_capacity(20);
    file.take(20)
        .read_to_end(&mut header)
        .map_err(|e| invalid(e.to_string()))?;
    if header.is_empty() && allow_missing {
        return Ok(());
    }
    if header.len() != 20 || &header[..16] != b"SQLite format 3\0" || header[18..20] != [1, 1] {
        return Err(invalid("expected rollback-journal SQLite file"));
    }
    Ok(())
}

/// Open an existing rollback-journal database without URI interpretation,
/// file creation, schema migration, WAL sidecars, or writable temp files.
pub fn read_only(path: &Path) -> Result<Connection> {
    if !std::fs::symlink_metadata(path)
        .map_err(|e| invalid(e.to_string()))?
        .is_file()
    {
        return Err(invalid("expected regular database file"));
    }
    reject_wal_header(path, false)?;
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let path = parent
        .canonicalize()
        .map_err(|e| invalid(e.to_string()))?
        .join(
            path.file_name()
                .ok_or_else(|| invalid("missing database file name"))?,
        );
    let db = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_ONLY
            | OpenFlags::SQLITE_OPEN_NO_MUTEX
            | OpenFlags::SQLITE_OPEN_NOFOLLOW,
    )?;
    db.execute_batch("PRAGMA query_only=ON; PRAGMA temp_store=MEMORY; PRAGMA trusted_schema=OFF;")?;
    db.busy_timeout(std::time::Duration::from_millis(200))?;
    db.set_limit(Limit::SQLITE_LIMIT_LENGTH, MAX_ROW_BYTES);
    Ok(db)
}

/// Coverage of one bounded result in a committed database snapshot.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct ReportCoverage {
    /// Minimum and maximum IDs included (zero for an empty page).
    pub first_id: i64,
    pub last_id: i64,
    /// Last allocated committed ID, even when the cutoff excludes it.
    pub high_water_id: i64,
    pub first_observed_us: Option<u64>,
    pub last_observed_us: Option<u64>,
    /// Eligible history was pruned or the selected row/byte limit was reached.
    pub truncated: bool,
}

/// Rows in observation order and their coverage in the same snapshot.
pub struct ReportPage<T> {
    pub rows: Vec<T>,
    pub coverage: ReportCoverage,
}

/// A short shared lock in rollback-journal mode. Drop before scoring.
pub struct PinnedRead<'a> {
    tx: Transaction<'a>,
    _row_limit: ReadLimit<'a>,
    lane: Lane,
    high_water: i64,
    floor: i64,
    pruned: Option<u64>,
    window: Option<u64>,
    limit: usize,
}

impl<'a> PinnedRead<'a> {
    /// Start a real read (BEGIN alone is deferred), fixing both rows and metadata.
    pub fn new(db: &'a Connection, lane: Lane) -> Result<Self> {
        let row_limit = ReadLimit::install(db);
        let tx = db.unchecked_transaction()?;
        let (floor,pruned,limit,window) = tx.query_row("SELECT floor_us, first_pruned_us, report_rows, window_us FROM measurement_retention WHERE slot=1",
            [], |r| Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?)))?;
        let mode: String = tx.pragma_query_value(None, "journal_mode", |r| r.get(0))?;
        if mode != "delete" && !(mode == "memory" && db.path().is_none_or(str::is_empty)) {
            return Err(invalid("report requires rollback-journal snapshot"));
        }
        let high_water = tx.query_row(
            "SELECT coalesce((SELECT seq FROM sqlite_sequence WHERE name=?1),0)",
            [lane.table()],
            |r| r.get(0),
        )?;
        Ok(Self {
            tx,
            _row_limit: row_limit,
            lane,
            high_water,
            floor,
            pruned,
            limit,
            window,
        })
    }

    /// Database snapshot for the store's scope and schema checks.
    pub fn connection(&self) -> &Connection {
        &self.tx
    }

    /// Read one indexed page. The first two columns are the ID and observation
    /// time. Store adapters supply fixed SQL column lists and validate the data.
    pub fn page<T, E>(
        &self,
        columns: &str,
        until: u64,
        limit: usize,
        mut decode: impl FnMut(&Row<'_>) -> std::result::Result<T, E>,
    ) -> std::result::Result<ReportPage<T>, E>
    where
        E: From<rusqlite::Error>,
    {
        let lane = self.lane;
        let (table, time, index) = (lane.table(), lane.time(), lane.index());
        let sql = format!(
            "SELECT id,{time},{columns} FROM {table} INDEXED BY {index}
            WHERE {time} BETWEEN ?1 AND ?2 ORDER BY {time} DESC,id DESC LIMIT ?3"
        );
        let limit = limit.min(self.limit).min(MAX_REPORT_ROWS);
        let upper = until.min(i64::MAX as u64);
        let lower = self.window.map_or(self.floor, |window| {
            self.floor.max(upper.saturating_sub(window) as i64)
        });
        let outside_window: bool = self.tx.query_row(
            &format!(
                "SELECT EXISTS(SELECT 1 FROM {table} INDEXED BY {index}
            WHERE {time} < ?1 AND {time} <= ?2)"
            ),
            (lower, upper),
            |r| r.get(0),
        )?;
        let mut stmt = self.tx.prepare(&sql)?;
        let mut cursor = stmt.query((lower, upper, limit + 1))?;
        let mut rows = Vec::new();
        let mut bytes = 0usize;
        let mut coverage = ReportCoverage {
            high_water_id: self.high_water,
            truncated: outside_window || self.pruned.is_some_and(|t| t <= until),
            ..Default::default()
        };
        while let Some(row) = cursor.next()? {
            if rows.len() == limit {
                coverage.truncated = true;
                break;
            }
            bytes = bytes.saturating_add(encoded_bytes(row)?);
            if bytes > MAX_PAGE_BYTES {
                coverage.truncated = true;
                break;
            }
            let id = row.get(0)?;
            let observed = row.get(1)?;
            if rows.is_empty() {
                coverage.last_observed_us = Some(observed);
                coverage.first_id = id;
                coverage.last_id = id;
            }
            coverage.first_id = coverage.first_id.min(id);
            coverage.last_id = coverage.last_id.max(id);
            coverage.first_observed_us = Some(observed);
            rows.push(decode(row)?);
        }
        rows.reverse();
        Ok(ReportPage { coverage, rows })
    }
}

fn encoded_bytes(row: &Row<'_>) -> Result<usize> {
    let mut total = 0;
    for idx in 0..row.as_ref().column_count() {
        total += match row.get_ref(idx)? {
            ValueRef::Text(data) | ValueRef::Blob(data) => data.len(),
            _ => 8,
        };
    }
    if total > MAX_ROW_BYTES as usize {
        return Err(invalid("measurement row exceeds byte limit"));
    }
    Ok(total)
}

/// Legacy all-row methods either return the complete bounded result or an
/// explicit error. Their callers cannot represent a truncated result.
pub fn complete_rows<T, E>(
    db: &Connection,
    sql: &str,
    mut decode: impl FnMut(&Row<'_>) -> std::result::Result<T, E>,
) -> std::result::Result<Vec<T>, E>
where
    E: From<rusqlite::Error>,
{
    let _row_limit = ReadLimit::install(db);
    let mut stmt = db.prepare(sql)?;
    let mut cursor = stmt.query([MAX_REPORT_ROWS + 1])?;
    let mut rows = Vec::new();
    let mut bytes = 0;
    while let Some(row) = cursor.next()? {
        bytes += encoded_bytes(row)?;
        if rows.len() == MAX_REPORT_ROWS || bytes > MAX_PAGE_BYTES {
            return Err(invalid("complete read exceeds report limit").into());
        }
        rows.push(decode(row)?);
    }
    Ok(rows)
}
