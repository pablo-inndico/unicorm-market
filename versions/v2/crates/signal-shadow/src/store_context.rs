//! Context columns, minute bars and the comparison view of the candidate
//! store (adapter). Added after the first schema, so old files upgrade.
use crate::{CandidateRow, CandidateStore};
use rusqlite::{Connection, params};
use v2_entry_signals::MinuteBar;

const ADDED_COLUMNS: [(&str, &str); 16] = [
    ("range_position_1h", "REAL"),
    ("range_position_4h", "REAL"),
    ("range_position_24h", "REAL"),
    ("to_high_1h_bps", "REAL"),
    ("to_low_1h_bps", "REAL"),
    ("vwap_deviation_bps", "REAL"),
    ("trend_z_1h", "REAL"),
    ("trend_efficiency_1h", "REAL"),
    ("utc_hour", "INTEGER"),
    ("context_bucket", "TEXT"),
    ("probability_basis", "TEXT"),
    ("control_expected_bps", "REAL"),
    ("advantage_bps", "REAL"),
    ("advantage_uncertainty_bps", "REAL"),
    ("settings_revision", "INTEGER"),
    ("sigma_forecast_bps", "REAL"),
];

/// First-passage frequencies and mean virtual net result per algorithm,
/// side and context bucket, next to the clock baseline of the same side
/// and bucket. Only resolved, uncensored candidates count.
const SUMMARY_VIEW: &str = "
CREATE TABLE IF NOT EXISTS signal_bar (
  minute INTEGER PRIMARY KEY, high REAL NOT NULL, low REAL NOT NULL, close REAL NOT NULL,
  traded_quote REAL NOT NULL, traded_base REAL NOT NULL);
DROP VIEW IF EXISTS signal_context_summary;
CREATE VIEW signal_context_summary AS
WITH resolved AS (
  SELECT algorithm, side, COALESCE(context_bucket, 'unknown') AS bucket, outcome,
         outcome_net_quote, notional_quote
  FROM signal_candidate WHERE outcome IN ('Target', 'Stop', 'Timeout')),
grouped AS (
  SELECT algorithm, side, bucket, COUNT(*) AS resolved,
         AVG(outcome = 'Target') AS target_rate, AVG(outcome = 'Stop') AS stop_rate,
         AVG(outcome = 'Timeout') AS timeout_rate,
         AVG(outcome_net_quote / notional_quote) * 10000.0 AS mean_net_bps
  FROM resolved GROUP BY algorithm, side, bucket)
SELECT g.algorithm, g.side, g.bucket, g.resolved, g.target_rate, g.stop_rate,
       g.timeout_rate, g.mean_net_bps, b.resolved AS baseline_resolved,
       b.target_rate AS baseline_target_rate, b.mean_net_bps AS baseline_mean_net_bps,
       g.mean_net_bps - b.mean_net_bps AS net_bps_over_baseline
FROM grouped g LEFT JOIN grouped b
  ON b.algorithm = 'baseline' AND b.side = g.side AND b.bucket = g.bucket;
";

pub(crate) fn upgrade(connection: &Connection) -> rusqlite::Result<()> {
    for (name, kind) in ADDED_COLUMNS {
        let present: i64 = connection.query_row(
            "SELECT COUNT(*) FROM pragma_table_info('signal_candidate') WHERE name = ?1",
            params![name],
            |row| row.get(0),
        )?;
        if present == 0 {
            // Rows written before the column existed stay NULL: unknown.
            let sql = format!("ALTER TABLE signal_candidate ADD COLUMN {name} {kind}");
            connection.execute_batch(&sql)?;
        }
    }
    connection.execute_batch(SUMMARY_VIEW)
}

impl CandidateStore {
    pub(crate) fn write_context(
        &self,
        candidate_id: i64,
        r: &CandidateRow,
    ) -> rusqlite::Result<()> {
        self.connection.execute(
            "UPDATE signal_candidate SET range_position_1h = ?2, range_position_4h = ?3,
               range_position_24h = ?4, to_high_1h_bps = ?5, to_low_1h_bps = ?6,
               vwap_deviation_bps = ?7, trend_z_1h = ?8, trend_efficiency_1h = ?9,
               utc_hour = ?10, context_bucket = ?11, probability_basis = ?12,
               control_expected_bps = ?13, advantage_bps = ?14,
               advantage_uncertainty_bps = ?15, settings_revision = ?16,
               sigma_forecast_bps = ?17
             WHERE candidate_id = ?1",
            params![
                candidate_id,
                r.range_position_1h,
                r.range_position_4h,
                r.range_position_24h,
                r.to_high_1h_bps,
                r.to_low_1h_bps,
                r.vwap_deviation_bps,
                r.trend_z_1h,
                r.trend_efficiency_1h,
                r.utc_hour,
                r.context_bucket,
                r.probability_basis,
                r.control_expected_bps,
                r.advantage_bps,
                r.advantage_uncertainty_bps,
                r.settings_revision as i64,
                r.sigma_forecast_bps,
            ],
        )?;
        Ok(())
    }
    /// Persists a completed minute bar; a later bar of the same minute wins.
    pub fn save_bar(&self, bar: &MinuteBar) -> rusqlite::Result<()> {
        self.connection.execute(
            "INSERT OR REPLACE INTO signal_bar (minute, high, low, close, traded_quote, traded_base)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                bar.minute as i64,
                bar.high,
                bar.low,
                bar.close,
                bar.traded_quote,
                bar.traded_base
            ],
        )?;
        Ok(())
    }
    /// Bars from `since_minute` on, oldest first.
    pub fn load_bars(&self, since_minute: u64) -> rusqlite::Result<Vec<MinuteBar>> {
        let mut statement = self.connection.prepare(
            "SELECT minute, high, low, close, traded_quote, traded_base FROM signal_bar
             WHERE minute >= ?1 ORDER BY minute",
        )?;
        let rows = statement.query_map(params![since_minute as i64], |row| {
            Ok(MinuteBar {
                minute: row.get::<_, i64>(0)? as u64,
                high: row.get(1)?,
                low: row.get(2)?,
                close: row.get(3)?,
                traded_quote: row.get(4)?,
                traded_base: row.get(5)?,
            })
        })?;
        rows.collect()
    }
}
