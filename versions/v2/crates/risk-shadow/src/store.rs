//! SQLite persistence of shadow runs, trades and events (adapter).
//! Operational state only; nothing confidential is ever written here.
use rusqlite::{Connection, params};
use std::path::Path;
use v2_risk_contracts::PlanFigures;
use v2_risk_simulation::{ExitReason, TradeReport};
use v2_runtime_core::UnixMicros;

/// First schema; later columns are added by `upgrade` so old files keep working.
pub(crate) const SCHEMA_V1: &str = "
CREATE TABLE IF NOT EXISTS shadow_open (
  slot INTEGER PRIMARY KEY CHECK (slot = 1), side TEXT NOT NULL, injected_fault TEXT NOT NULL,
  venue_fault TEXT NOT NULL, protection_confirmed INTEGER NOT NULL,
  counterfactual INTEGER NOT NULL, opened_at_us INTEGER NOT NULL,
  last_seen_us INTEGER NOT NULL, held_blind_us INTEGER NOT NULL,
  unprotected_us INTEGER NOT NULL, numbers TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS shadow_run (
  run_id INTEGER PRIMARY KEY, started_at_us INTEGER NOT NULL, symbol TEXT NOT NULL,
  mode TEXT NOT NULL, note TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS shadow_trade (
  trade_id INTEGER PRIMARY KEY, run_id INTEGER NOT NULL REFERENCES shadow_run(run_id),
  side TEXT NOT NULL, entry_class TEXT NOT NULL, exit_reason TEXT NOT NULL,
  opened_at_us INTEGER NOT NULL, closed_at_us INTEGER NOT NULL, holding_us INTEGER NOT NULL,
  quantity REAL NOT NULL, entry_price REAL NOT NULL, exit_price REAL NOT NULL,
  target_price REAL NOT NULL, stop_price REAL NOT NULL, entry_spread_bps REAL NOT NULL,
  gross_quote REAL NOT NULL, cost_quote REAL NOT NULL, net_quote REAL NOT NULL,
  net_bps REAL NOT NULL, planned_worst_loss_quote REAL NOT NULL,
  loss_beyond_plan_quote REAL NOT NULL, cost_reconciliation TEXT NOT NULL,
  max_favorable_bps REAL NOT NULL, max_adverse_bps REAL NOT NULL,
  held_blind_us INTEGER NOT NULL, held_past_deadline_us INTEGER NOT NULL,
  unprotected_us INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS shadow_event (
  event_id INTEGER PRIMARY KEY, run_id INTEGER NOT NULL REFERENCES shadow_run(run_id),
  at_us INTEGER NOT NULL, kind TEXT NOT NULL, detail TEXT NOT NULL);
";

/// Columns added after the first schema, with their SQL type.
const ADDED_COLUMNS: [(&str, &str); 15] = [
    ("entry_liquidity", "TEXT"),
    ("exit_liquidity", "TEXT"),
    ("entry_notional_quote", "REAL"),
    ("margin_used_quote", "REAL"),
    ("maker_fee_bps", "REAL"),
    ("taker_fee_bps", "REAL"),
    ("entry_fee_quote", "REAL"),
    ("exit_fee_quote", "REAL"),
    ("half_spread_quote", "REAL"),
    ("impact_quote", "REAL"),
    ("counterfactual", "INTEGER"),
    ("injected_fault", "TEXT"),
    ("blocked_by", "TEXT"),
    ("target_distance_bps", "REAL"),
    ("stop_distance_bps", "REAL"),
];

/// A closed trade as needed to rebuild the limit ledger after a restart.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ClosedTrade {
    pub closed_at_us: UnixMicros,
    pub net_quote: f64,
    pub by_stop: bool,
}

/// Totals over every closed shadow trade in the file.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Summary {
    pub trades: u64,
    pub targets: u64,
    pub stops: u64,
    pub net_quote: f64,
    pub cost_quote: f64,
    pub cost_divergences: u64,
}

/// One SQLite file and the run currently writing to it.
pub struct Store {
    pub(crate) connection: Connection,
    run_id: i64,
}

impl Store {
    pub fn open(path: &Path) -> rusqlite::Result<Self> {
        Self::prepare(Connection::open(path)?)
    }
    pub fn in_memory() -> rusqlite::Result<Self> {
        Self::prepare(Connection::open_in_memory()?)
    }
    pub(crate) fn prepare(connection: Connection) -> rusqlite::Result<Self> {
        connection.execute_batch(SCHEMA_V1)?;
        for (name, kind) in ADDED_COLUMNS {
            let present: i64 = connection.query_row(
                "SELECT COUNT(*) FROM pragma_table_info('shadow_trade') WHERE name = ?1",
                params![name],
                |row| row.get(0),
            )?;
            if present == 0 {
                // Rows written before the column existed stay NULL: unknown, not zero.
                connection.execute_batch(&format!(
                    "ALTER TABLE shadow_trade ADD COLUMN {name} {kind}"
                ))?;
            }
        }
        Ok(Self {
            connection,
            run_id: 0,
        })
    }
    /// Starts a run; later trades and events belong to it.
    pub fn start_run(
        &mut self,
        at_us: UnixMicros,
        symbol: &str,
        note: &str,
    ) -> rusqlite::Result<()> {
        self.connection.execute(
            "INSERT INTO shadow_run (started_at_us, symbol, mode, note) VALUES (?1, ?2, 'SHADOW', ?3)",
            params![at_us as i64, symbol, note],
        )?;
        self.run_id = self.connection.last_insert_rowid();
        Ok(())
    }
    pub fn record_event(
        &self,
        at_us: UnixMicros,
        kind: &str,
        detail: &str,
    ) -> rusqlite::Result<()> {
        self.connection.execute(
            "INSERT INTO shadow_event (run_id, at_us, kind, detail) VALUES (?1, ?2, ?3, ?4)",
            params![self.run_id, at_us as i64, kind, detail],
        )?;
        Ok(())
    }
    /// Persists one closed shadow trade with the plan it was opened under.
    pub fn record_trade(
        &self,
        r: &TradeReport,
        plan: &PlanFigures,
        fault: &str,
    ) -> rusqlite::Result<()> {
        self.connection.execute(
            "INSERT INTO shadow_trade (run_id, side, entry_class, exit_reason, opened_at_us,
               closed_at_us, holding_us, quantity, entry_price, exit_price, target_price,
               stop_price, entry_spread_bps, gross_quote, cost_quote, net_quote, net_bps,
               planned_worst_loss_quote, loss_beyond_plan_quote, cost_reconciliation,
               max_favorable_bps, max_adverse_bps, held_blind_us, held_past_deadline_us,
               unprotected_us, entry_liquidity, exit_liquidity, entry_notional_quote,
               margin_used_quote, maker_fee_bps, taker_fee_bps, entry_fee_quote, exit_fee_quote,
               half_spread_quote, impact_quote, counterfactual, injected_fault, blocked_by,
               target_distance_bps, stop_distance_bps)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,?18,?19,?20,
               ?21,?22,?23,?24,?25,?26,?27,?28,?29,?30,?31,?32,?33,?34,?35,?36,?37,?38,?39,?40)",
            params![
                self.run_id,
                format!("{:?}", r.side),
                format!("{:?}", r.entry_class),
                format!("{:?}", r.exit),
                r.opened_at_us as i64,
                r.closed_at_us as i64,
                r.holding_us as i64,
                r.quantity,
                r.entry_price,
                r.exit_price,
                plan.target.exit_price,
                plan.stop.exit_price,
                plan.origin_spread_bps,
                r.gross_quote,
                r.cost_quote,
                r.net_quote,
                r.net_bps,
                r.planned_worst_loss_quote,
                r.loss_beyond_plan_quote,
                format!("{:?}", r.cost_reconciliation),
                r.max_favorable_bps,
                r.max_adverse_bps,
                r.held_blind_us as i64,
                r.held_past_deadline_us as i64,
                r.unprotected_us as i64,
                format!("{:?}", r.entry_liquidity),
                format!("{:?}", r.exit_liquidity),
                r.entry_notional_quote,
                r.margin_used_quote,
                r.fees.maker_bps,
                r.fees.taker_bps,
                r.entry_fee_quote,
                r.exit_fee_quote,
                r.half_spread_quote,
                r.impact_quote,
                r.counterfactual,
                fault,
                r.blocked_by
                    .map(|(rule, outcome)| format!("{rule:?} {outcome:?}")),
                (plan.target.exit_price / plan.origin_midpoint - 1.0).abs() * 10_000.0,
                (plan.stop.exit_price / plan.origin_midpoint - 1.0).abs() * 10_000.0,
            ],
        )?;
        Ok(())
    }
    /// Persists a vetoed candidate with the rule that blocked it.
    pub fn record_veto(&self, r: &TradeReport) -> rusqlite::Result<()> {
        let detail = match r.blocked_by {
            Some((rule, outcome)) => format!("{:?} {rule:?} {outcome:?}", r.side),
            None => format!("{:?} blocked, rule not reported", r.side),
        };
        self.record_event(r.opened_at_us, "veto", &detail)
    }
    #[cfg(test)]
    pub(crate) fn connection(&self) -> &Connection {
        &self.connection
    }
    /// Real-limit trades closed at or after `since_us`, oldest first, across
    /// all runs. Counterfactual measurements never rebuild the limits.
    pub fn closed_trades_since(&self, since_us: UnixMicros) -> rusqlite::Result<Vec<ClosedTrade>> {
        let mut statement = self.connection.prepare(
            "SELECT closed_at_us, net_quote, exit_reason FROM shadow_trade
             WHERE closed_at_us >= ?1 AND COALESCE(counterfactual, 0) = 0 ORDER BY closed_at_us, trade_id",
        )?;
        let stop = format!("{:?}", ExitReason::VenueStop);
        let rows = statement.query_map(params![since_us as i64], |row| {
            Ok(ClosedTrade {
                closed_at_us: row.get::<_, i64>(0)? as u64,
                net_quote: row.get(1)?,
                by_stop: row.get::<_, String>(2)? == stop,
            })
        })?;
        rows.collect()
    }
    pub fn summary(&self) -> rusqlite::Result<Summary> {
        self.connection.query_row(
            "SELECT COUNT(*), COALESCE(SUM(exit_reason = 'Target'), 0),
               COALESCE(SUM(exit_reason = 'VenueStop'), 0), COALESCE(SUM(net_quote), 0.0),
               COALESCE(SUM(cost_quote), 0.0),
               COALESCE(SUM(cost_reconciliation <> 'WithinTolerance'), 0)
             FROM shadow_trade",
            [],
            |row| {
                Ok(Summary {
                    trades: row.get::<_, i64>(0)? as u64,
                    targets: row.get::<_, i64>(1)? as u64,
                    stops: row.get::<_, i64>(2)? as u64,
                    net_quote: row.get(3)?,
                    cost_quote: row.get(4)?,
                    cost_divergences: row.get::<_, i64>(5)? as u64,
                })
            },
        )
    }
}
