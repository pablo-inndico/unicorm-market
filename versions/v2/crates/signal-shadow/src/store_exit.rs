//! Persistence of the exit lab (adapter): phantom policy results, response
//! returns and sampled path per candidate, and what the lab learned (grid
//! cells and their reliability score) so a restart does not forget it.
use crate::{CandidateStore, ExitLab, Followed};
use rusqlite::{Connection, params};
use v2_entry_signals::{GridCell, Reliability};
use v2_operation_settings::Horizons;
use v2_risk_contracts::TradeSide;
use v2_risk_simulation::{PhantomExit, PolicyKind};

/// `signal_exit_policy_summary` compares every policy with the static one
/// on the same candidates (paired), per algorithm.
const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS signal_exit_policy (
  candidate_id INTEGER NOT NULL, policy TEXT NOT NULL, exit TEXT NOT NULL,
  elapsed_us INTEGER NOT NULL, gross_bps REAL NOT NULL, net_bps REAL NOT NULL,
  PRIMARY KEY (candidate_id, policy));
CREATE TABLE IF NOT EXISTS signal_response (
  candidate_id INTEGER NOT NULL, horizon_secs INTEGER NOT NULL, return_bps REAL NOT NULL,
  PRIMARY KEY (candidate_id, horizon_secs));
CREATE TABLE IF NOT EXISTS signal_path_sample (
  candidate_id INTEGER NOT NULL, elapsed_ms INTEGER NOT NULL, return_bps REAL NOT NULL,
  PRIMARY KEY (candidate_id, elapsed_ms));
CREATE TABLE IF NOT EXISTS signal_passage_cell (
  side TEXT NOT NULL, cell INTEGER NOT NULL, targets INTEGER NOT NULL, stops INTEGER NOT NULL,
  timeouts INTEGER NOT NULL, timeout_position_sum REAL NOT NULL, PRIMARY KEY (side, cell));
CREATE TABLE IF NOT EXISTS signal_passage_reliability (
  side TEXT PRIMARY KEY, time_bins INTEGER NOT NULL, position_bins INTEGER NOT NULL,
  scored INTEGER NOT NULL, grid_sum REAL NOT NULL, prior_sum REAL NOT NULL);
DROP VIEW IF EXISTS signal_exit_policy_summary;
CREATE VIEW signal_exit_policy_summary AS
SELECT c.algorithm, p.policy, COUNT(*) AS candidates, AVG(p.net_bps) AS mean_net_bps,
       AVG(p.gross_bps) AS mean_gross_bps, AVG(p.elapsed_us) / 1000000.0 AS mean_holding_secs,
       AVG(p.net_bps - s.net_bps) AS net_bps_over_static,
       AVG((p.net_bps - s.net_bps) * (p.net_bps - s.net_bps)) AS squared_difference,
       AVG(p.exit NOT IN ('Target', 'Stop', 'Deadline')) AS economic_exit_rate
FROM signal_exit_policy p
JOIN signal_exit_policy s ON s.candidate_id = p.candidate_id AND s.policy = 'static'
JOIN signal_candidate c ON c.candidate_id = p.candidate_id
GROUP BY c.algorithm, p.policy;
";

const SIDES: [(TradeSide, &str); 2] = [(TradeSide::Long, "Long"), (TradeSide::Short, "Short")];

pub(crate) fn upgrade(connection: &Connection) -> rusqlite::Result<()> {
    connection.execute_batch(SCHEMA)
}

impl CandidateStore {
    /// Writes everything measured on one followed candidate, atomically.
    /// A policy without a result is not written: unknown is not zero.
    pub fn save_followed(&self, followed: &Followed, horizons: &Horizons) -> rusqlite::Result<()> {
        let transaction = self.connection.unchecked_transaction()?;
        let id = followed.candidate_id;
        for (kind, result) in PolicyKind::ALL.iter().zip(followed.results) {
            let Some(result) = result else {
                continue;
            };
            let exit = match result.exit {
                PhantomExit::Target => "Target".to_owned(),
                PhantomExit::Stop => "Stop".to_owned(),
                PhantomExit::Deadline => "Deadline".to_owned(),
                PhantomExit::Economic(reason) => format!("{reason:?}"),
            };
            transaction.execute(
                "INSERT OR REPLACE INTO signal_exit_policy
                   (candidate_id, policy, exit, elapsed_us, gross_bps, net_bps)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                params![
                    id,
                    kind.name(),
                    exit,
                    result.elapsed_us as i64,
                    result.gross_bps,
                    result.net_bps
                ],
            )?;
        }
        for (horizon_secs, response) in horizons.0.iter().zip(followed.responses) {
            if let Some(return_bps) = response {
                transaction.execute(
                    "INSERT OR REPLACE INTO signal_response (candidate_id, horizon_secs, return_bps)
                     VALUES (?1, ?2, ?3)",
                    params![id, *horizon_secs as i64, return_bps],
                )?;
            }
        }
        for (elapsed_ms, return_bps) in followed.trace.points() {
            transaction.execute(
                "INSERT OR REPLACE INTO signal_path_sample (candidate_id, elapsed_ms, return_bps)
                 VALUES (?1, ?2, ?3)",
                params![id, elapsed_ms, f64::from(return_bps)],
            )?;
        }
        transaction.commit()
    }
    /// Persists the grids and their reliability scores.
    pub fn save_learning(&self, lab: &ExitLab) -> rusqlite::Result<()> {
        let transaction = self.connection.unchecked_transaction()?;
        let (time_bins, position_bins) = lab.grid_shape();
        for (side, name) in SIDES {
            for (index, cell) in lab.grid(side).cells() {
                transaction.execute(
                    "INSERT OR REPLACE INTO signal_passage_cell
                       (side, cell, targets, stops, timeouts, timeout_position_sum)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                    params![
                        name,
                        index as i64,
                        cell.targets,
                        cell.stops,
                        cell.timeouts,
                        cell.timeout_position_sum
                    ],
                )?;
            }
            let (scored, grid_sum, prior_sum) = lab.reliability(side).sums();
            transaction.execute(
                "INSERT OR REPLACE INTO signal_passage_reliability
                   (side, time_bins, position_bins, scored, grid_sum, prior_sum)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                params![
                    name,
                    time_bins as i64,
                    position_bins as i64,
                    scored as i64,
                    grid_sum,
                    prior_sum
                ],
            )?;
        }
        transaction.commit()
    }
    /// Restores grids, scores and response curves. A grid persisted with
    /// another shape is left out: it starts again from the prior. Returns
    /// the restored cells and response observations.
    pub fn restore_learning(&self, lab: &mut ExitLab) -> rusqlite::Result<(usize, usize)> {
        let (time_bins, position_bins) = lab.grid_shape();
        let mut cells = 0;
        for (side, name) in SIDES {
            let mut statement = self.connection.prepare(
                "SELECT scored, grid_sum, prior_sum FROM signal_passage_reliability
                 WHERE side = ?1 AND time_bins = ?2 AND position_bins = ?3",
            )?;
            let shape = params![name, time_bins as i64, position_bins as i64];
            let mut rows = statement.query(shape)?;
            let Some(row) = rows.next()? else {
                continue;
            };
            let scored: i64 = row.get(0)?;
            let reliability = Reliability::restore(scored as u64, row.get(1)?, row.get(2)?);
            lab.restore_reliability(side, reliability);
            let mut statement = self.connection.prepare(
                "SELECT cell, targets, stops, timeouts, timeout_position_sum
                 FROM signal_passage_cell WHERE side = ?1",
            )?;
            let mut rows = statement.query(params![name])?;
            while let Some(row) = rows.next()? {
                let index: i64 = row.get(0)?;
                let cell = GridCell {
                    targets: row.get(1)?,
                    stops: row.get(2)?,
                    timeouts: row.get(3)?,
                    timeout_position_sum: row.get(4)?,
                };
                cells += usize::from(lab.restore_cell(side, index as usize, cell));
            }
        }
        Ok((cells, self.restore_responses(lab)?))
    }
}
