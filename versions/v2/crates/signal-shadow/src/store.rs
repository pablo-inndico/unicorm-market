//! SQLite persistence of signal candidates (adapter). It shares the file of
//! the shadow trades; nothing confidential is ever written here.
use crate::{Algorithm, CandidateRow};
use rusqlite::{Connection, OptionalExtension, params};
use std::path::Path;
use std::time::Duration;
use v2_entry_signals::{ContextBucket, PathOutcome};
use v2_risk_contracts::TradeSide;
use v2_runtime_core::UnixMicros;

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS signal_candidate (
  candidate_id INTEGER PRIMARY KEY, run_id INTEGER NOT NULL, at_us INTEGER NOT NULL,
  algorithm TEXT NOT NULL, side TEXT NOT NULL, signal_value REAL NOT NULL,
  signal_detail TEXT NOT NULL, mid REAL NOT NULL, spread_bps REAL NOT NULL,
  sigma_bps REAL NOT NULL, target_bps REAL NOT NULL, stop_bps REAL NOT NULL,
  quantity REAL, notional_quote REAL, margin_quote REAL, entry_liquidity TEXT,
  target_liquidity TEXT, stop_liquidity TEXT, timeout_liquidity TEXT,
  target_cost_quote REAL, stop_cost_quote REAL, timeout_cost_quote REAL,
  target_net_quote REAL, stop_net_quote REAL, worst_loss_quote REAL, samples INTEGER,
  p_target REAL, p_stop REAL, p_timeout REAL, expected_bps REAL, uncertainty_bps REAL,
  decision TEXT NOT NULL, blocked_by TEXT, trade_id INTEGER, outcome TEXT,
  outcome_at_us INTEGER, outcome_return_bps REAL, outcome_net_quote REAL);
CREATE TABLE IF NOT EXISTS signal_open (
  slot INTEGER PRIMARY KEY CHECK (slot = 1), candidate_id INTEGER NOT NULL);
";

fn side_text(side: TradeSide) -> &'static str {
    match side {
        TradeSide::Long => "Long",
        TradeSide::Short => "Short",
    }
}

/// The candidate tables of one shadow file.
pub struct CandidateStore {
    pub(crate) connection: Connection,
    run_id: i64,
}

impl CandidateStore {
    pub fn open(path: &Path) -> rusqlite::Result<Self> {
        Self::prepare(Connection::open(path)?)
    }
    pub fn in_memory() -> rusqlite::Result<Self> {
        Self::prepare(Connection::open_in_memory()?)
    }
    fn prepare(connection: Connection) -> rusqlite::Result<Self> {
        connection.busy_timeout(Duration::from_secs(2))?;
        connection.execute_batch(SCHEMA)?;
        crate::store_context::upgrade(&connection)?;
        crate::store_settings::upgrade(&connection)?;
        crate::store_exit::upgrade(&connection)?;
        Ok(Self {
            connection,
            run_id: 0,
        })
    }
    /// Adopts the run the trade store just started in the same file.
    pub fn adopt_latest_run(&mut self) -> rusqlite::Result<()> {
        let sql = "SELECT COALESCE(MAX(run_id), 0) FROM shadow_run";
        self.run_id = self.connection.query_row(sql, [], |row| row.get(0))?;
        Ok(())
    }
    /// The trade the trade store wrote last in the same file.
    pub fn latest_trade_id(&self) -> rusqlite::Result<Option<i64>> {
        let sql = "SELECT MAX(trade_id) FROM shadow_trade";
        self.connection.query_row(sql, [], |row| row.get(0))
    }
    pub fn insert(&self, r: &CandidateRow) -> rusqlite::Result<i64> {
        self.connection.execute(
            "INSERT INTO signal_candidate (run_id, at_us, algorithm, side, signal_value,
               signal_detail, mid, spread_bps, sigma_bps, target_bps, stop_bps, quantity,
               notional_quote, margin_quote, entry_liquidity, target_liquidity, stop_liquidity,
               timeout_liquidity, target_cost_quote, stop_cost_quote, timeout_cost_quote,
               target_net_quote, stop_net_quote, worst_loss_quote, samples, p_target, p_stop,
               p_timeout, expected_bps, uncertainty_bps, decision, blocked_by)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,?18,?19,?20,
               ?21,?22,?23,?24,?25,?26,?27,?28,?29,?30,?31,?32)",
            params![
                self.run_id,
                r.at_us as i64,
                r.algorithm.name(),
                side_text(r.side),
                r.signal_value,
                r.signal_detail,
                r.mid,
                r.spread_bps,
                r.sigma_bps,
                r.target_bps,
                r.stop_bps,
                r.quantity,
                r.notional_quote,
                r.margin_quote,
                r.entry_liquidity,
                r.target_liquidity,
                r.stop_liquidity,
                r.timeout_liquidity,
                r.target_cost_quote,
                r.stop_cost_quote,
                r.timeout_cost_quote,
                r.target_net_quote,
                r.stop_net_quote,
                r.worst_loss_quote,
                r.samples,
                r.p_target,
                r.p_stop,
                r.p_timeout,
                r.expected_bps,
                r.uncertainty_bps,
                r.decision,
                r.blocked_by,
            ],
        )?;
        let candidate_id = self.connection.last_insert_rowid();
        self.write_context(candidate_id, r)?;
        Ok(candidate_id)
    }
    /// Records how the virtual path of a candidate ended.
    pub fn resolve(
        &self,
        candidate_id: i64,
        outcome: PathOutcome,
        at_us: UnixMicros,
        return_bps: f64,
        net_quote: f64,
    ) -> rusqlite::Result<()> {
        let name = match outcome {
            PathOutcome::Target => "Target",
            PathOutcome::Stop => "Stop",
            PathOutcome::Timeout { .. } => "Timeout",
            PathOutcome::Censored => "Censored",
        };
        // A censored path has no return and no result: unknown, not zero.
        let known = outcome != PathOutcome::Censored;
        self.connection.execute(
            "UPDATE signal_candidate SET outcome = ?2, outcome_at_us = ?3,
               outcome_return_bps = ?4, outcome_net_quote = ?5 WHERE candidate_id = ?1",
            params![
                candidate_id,
                name,
                at_us as i64,
                known.then_some(return_bps),
                known.then_some(net_quote)
            ],
        )?;
        Ok(())
    }
    /// Paths a previous process left open were not observed to their end.
    pub fn censor_unresolved(&self, at_us: UnixMicros) -> rusqlite::Result<usize> {
        self.connection.execute(
            "UPDATE signal_candidate SET outcome = 'Censored', outcome_at_us = ?1
             WHERE outcome IS NULL AND decision <> 'NoPlan'",
            params![at_us as i64],
        )
    }
    /// Resolved, uncensored outcomes in resolution order: the calibration
    /// of a restarted process is rebuilt from them.
    pub fn resolved_outcomes(
        &self,
    ) -> rusqlite::Result<Vec<(Algorithm, TradeSide, ContextBucket, PathOutcome)>> {
        let mut statement = self.connection.prepare(
            "SELECT algorithm, side, outcome, outcome_return_bps, context_bucket
             FROM signal_candidate
             WHERE outcome IN ('Target', 'Stop', 'Timeout') ORDER BY outcome_at_us, candidate_id",
        )?;
        let rows = statement.query_map([], |row| {
            let algorithm: String = row.get(0)?;
            let side: String = row.get(1)?;
            let outcome: String = row.get(2)?;
            let return_bps: Option<f64> = row.get(3)?;
            let bucket: Option<String> = row.get(4)?;
            Ok((algorithm, side, outcome, return_bps, bucket))
        })?;
        let mut outcomes = Vec::new();
        for row in rows {
            let (algorithm, side, outcome, return_bps, bucket) = row?;
            let bucket = ContextBucket::parse(bucket.as_deref().unwrap_or_default());
            let Some(algorithm) = Algorithm::parse(&algorithm) else {
                continue;
            };
            let side = match side.as_str() {
                "Long" => TradeSide::Long,
                _ => TradeSide::Short,
            };
            let outcome = match (outcome.as_str(), return_bps) {
                ("Target", _) => PathOutcome::Target,
                ("Stop", _) => PathOutcome::Stop,
                (_, Some(return_bps)) => PathOutcome::Timeout { return_bps },
                _ => continue,
            };
            outcomes.push((algorithm, side, bucket, outcome));
        }
        Ok(outcomes)
    }
    /// Remembers which candidate owns the open shadow position.
    pub fn set_open_candidate(&self, candidate_id: i64) -> rusqlite::Result<()> {
        let sql = "INSERT OR REPLACE INTO signal_open (slot, candidate_id) VALUES (1, ?1)";
        self.connection.execute(sql, params![candidate_id])?;
        Ok(())
    }
    pub fn open_candidate(&self) -> rusqlite::Result<Option<i64>> {
        let sql = "SELECT candidate_id FROM signal_open WHERE slot = 1";
        self.connection
            .query_row(sql, [], |row| row.get(0))
            .optional()
    }
    /// Links the closed trade to its candidate and frees its slot, if it
    /// held the persisted one.
    pub fn link_trade(&self, candidate_id: i64, trade_id: i64) -> rusqlite::Result<()> {
        let sql = "UPDATE signal_candidate SET trade_id = ?2 WHERE candidate_id = ?1";
        self.connection
            .execute(sql, params![candidate_id, trade_id])?;
        let sql = "DELETE FROM signal_open WHERE candidate_id = ?1";
        self.connection.execute(sql, params![candidate_id])?;
        Ok(())
    }
    pub fn trade_of(&self, candidate_id: i64) -> rusqlite::Result<Option<i64>> {
        let sql = "SELECT trade_id FROM signal_candidate WHERE candidate_id = ?1";
        self.connection
            .query_row(sql, params![candidate_id], |row| row.get(0))
    }
    pub fn outcome_of(&self, candidate_id: i64) -> rusqlite::Result<Option<String>> {
        let sql = "SELECT outcome FROM signal_candidate WHERE candidate_id = ?1";
        self.connection
            .query_row(sql, params![candidate_id], |row| row.get(0))
    }
}
