//! SQLite log of the simulation chain: every candidate, its verdict with
//! the vetoing rules, every resolved path and every closed trade, each
//! row stamped with the fingerprint of the settings in force. It shares
//! its file with the open-position slot, so one writer keeps both.
use rusqlite::{Connection, params};
use v2_entry_flow::{Candidate, FlowRecord, Resolved, Source, Verdict};
use v2_entry_signals::{Direction, PathOutcome};
use v2_risk_contracts::TradeSide;
use v2_risk_simulation::{OpenState, TradeReport};

use crate::{SqlitePositionStore, StoreError};

/// Where the writer puts what the chain produced. A port, so a slow or
/// failing store can stand in for SQLite.
pub trait FlowSink {
    /// Keeps one record.
    ///
    /// # Errors
    /// When the record could not be kept; it is then lost and counted.
    fn append(&mut self, record: &FlowRecord) -> Result<(), StoreError>;
    /// Keeps the open position, or empties the slot once it closed.
    ///
    /// # Errors
    /// When the slot could not be written.
    fn position(&mut self, state: Option<&OpenState>) -> Result<(), StoreError>;
}

/// One stored row, as text.
#[derive(Clone, Debug, PartialEq)]
pub struct FlowRow {
    pub at_us: u64,
    /// `candidate`, `resolved` or `trade`.
    pub kind: String,
    pub source: String,
    pub side: String,
    pub verdict: String,
    /// Vetoing rules, comma separated, in table order.
    pub rules: String,
    pub settings_fingerprint: u64,
    /// The numbers of the record as `key=value` pairs.
    pub detail: String,
}

/// The chain log in SQLite.
pub struct SqliteFlowLog {
    connection: Connection,
    slot: SqlitePositionStore,
    settings_fingerprint: u64,
}

fn database(error: rusqlite::Error) -> StoreError {
    StoreError::Database(error.to_string())
}

const fn source_word(source: Source) -> &'static str {
    match source {
        Source::Fusion => "fusion",
        Source::Clock => "clock",
    }
}

const fn side_word(side: TradeSide) -> &'static str {
    match side {
        TradeSide::Long => "long",
        TradeSide::Short => "short",
    }
}

fn candidate_row(
    candidate: &Candidate,
) -> (
    u64,
    &'static str,
    &'static str,
    &'static str,
    String,
    String,
    String,
) {
    let (verdict, rules) = match &candidate.verdict {
        Verdict::Vetoed(rules) => {
            let names: Vec<String> = rules.iter().map(|(rule, _)| format!("{rule:?}")).collect();
            ("Vetoed".to_owned(), names.join(","))
        }
        Verdict::Refused(error) => (format!("Refused({error:?})"), String::new()),
        other => (format!("{other:?}"), String::new()),
    };
    let mut detail = format!("mid={};spread_bps={}", candidate.mid, candidate.spread_bps);
    if let Some(barriers) = candidate.barriers {
        detail += &format!(
            ";target_bps={};stop_bps={};sigma_bps={}",
            barriers.target_bps, barriers.stop_bps, barriers.sigma_bps
        );
    }
    if let Some(figures) = candidate.figures {
        detail += &format!(
            ";quantity={};notional_quote={};target_net_quote={};stop_net_quote={}",
            figures.quantity,
            figures.entry_notional_quote,
            figures.target.net_quote,
            figures.stop.net_quote
        );
    }
    if let Some(assessment) = candidate.assessment {
        let (p, u) = (assessment.probabilities, assessment.utility);
        detail += &format!(
            ";p_target={};p_stop={};p_timeout={};samples={};expected_bps={};uncertainty_bps={}",
            p.target, p.stop, p.timeout, assessment.samples, u.expected_bps, u.uncertainty_bps
        );
    }
    if let Some(advantage) = candidate.advantage {
        detail += &format!(
            ";control_expected_bps={};advantage_bps={};advantage_uncertainty_bps={}",
            advantage.control_expected_bps, advantage.advantage_bps, advantage.uncertainty_bps
        );
    }
    let (source, side) = (source_word(candidate.source), side_word(candidate.side));
    (
        candidate.at_us,
        "candidate",
        source,
        side,
        verdict,
        rules,
        detail,
    )
}

fn resolved_row(
    resolved: &Resolved,
) -> (
    u64,
    &'static str,
    &'static str,
    &'static str,
    String,
    String,
    String,
) {
    let side = match resolved.side {
        Direction::Up => "long",
        Direction::Down => "short",
    };
    let (verdict, detail) = match resolved.outcome {
        PathOutcome::Timeout { return_bps } => ("Timeout", format!("return_bps={return_bps}")),
        PathOutcome::Target => ("Target", String::new()),
        PathOutcome::Stop => ("Stop", String::new()),
        PathOutcome::Censored => ("Censored", String::new()),
    };
    let source = source_word(resolved.source);
    (
        resolved.opened_at_us,
        "resolved",
        source,
        side,
        verdict.to_owned(),
        String::new(),
        detail,
    )
}

fn trade_row(
    report: &TradeReport,
) -> (
    u64,
    &'static str,
    &'static str,
    &'static str,
    String,
    String,
    String,
) {
    let detail = format!(
        "closed_at_us={};quantity={};entry_price={};exit_price={};gross_quote={};cost_quote={};\
         net_quote={};net_bps={};entry_fee_quote={};exit_fee_quote={};half_spread_quote={};\
         impact_quote={}",
        report.closed_at_us,
        report.quantity,
        report.entry_price,
        report.exit_price,
        report.gross_quote,
        report.cost_quote,
        report.net_quote,
        report.net_bps,
        report.entry_fee_quote,
        report.exit_fee_quote,
        report.half_spread_quote,
        report.impact_quote
    );
    let verdict = format!("{:?}", report.exit);
    (
        report.opened_at_us,
        "trade",
        "fusion",
        side_word(report.side),
        verdict,
        String::new(),
        detail,
    )
}

impl SqliteFlowLog {
    /// The log in the SQLite file at `path`, created when missing; rows
    /// are stamped with `settings_fingerprint`.
    ///
    /// # Errors
    /// When SQLite cannot open the file or create a table.
    pub fn open(path: &std::path::Path, settings_fingerprint: u64) -> Result<Self, StoreError> {
        let open = || Connection::open(path).map_err(database);
        Self::over(open()?, open()?, settings_fingerprint)
    }

    /// The log over two connections to the same database.
    ///
    /// # Errors
    /// When SQLite refuses to create a table.
    pub fn over(
        connection: Connection,
        slot: Connection,
        settings_fingerprint: u64,
    ) -> Result<Self, StoreError> {
        connection
            .execute(
                "CREATE TABLE IF NOT EXISTS entry_flow_record (
                   id INTEGER PRIMARY KEY AUTOINCREMENT, at_us INTEGER NOT NULL,
                   kind TEXT NOT NULL, source TEXT NOT NULL, side TEXT NOT NULL,
                   verdict TEXT NOT NULL, rules TEXT NOT NULL,
                   settings_fingerprint TEXT NOT NULL, detail TEXT NOT NULL)",
                [],
            )
            .map_err(database)?;
        Ok(Self {
            connection,
            slot: SqlitePositionStore::new(slot)?,
            settings_fingerprint,
        })
    }

    /// The position a previous process left open, if any.
    ///
    /// # Errors
    /// When SQLite fails or the slot holds something this store did not write.
    pub fn open_position(&self) -> Result<Option<OpenState>, StoreError> {
        self.slot.load()
    }

    /// Every row, in the order it was written.
    ///
    /// # Errors
    /// When SQLite fails.
    pub fn rows(&self) -> Result<Vec<FlowRow>, StoreError> {
        let mut statement = self
            .connection
            .prepare(
                "SELECT at_us, kind, source, side, verdict, rules, settings_fingerprint, detail
                 FROM entry_flow_record ORDER BY id",
            )
            .map_err(database)?;
        let rows = statement
            .query_map([], |row| {
                let fingerprint: String = row.get(6)?;
                Ok(FlowRow {
                    at_us: row.get::<_, i64>(0)?.cast_unsigned(),
                    kind: row.get(1)?,
                    source: row.get(2)?,
                    side: row.get(3)?,
                    verdict: row.get(4)?,
                    rules: row.get(5)?,
                    settings_fingerprint: fingerprint.parse().unwrap_or_default(),
                    detail: row.get(7)?,
                })
            })
            .map_err(database)?;
        rows.collect::<Result<Vec<_>, _>>().map_err(database)
    }
}

impl FlowSink for SqliteFlowLog {
    fn append(&mut self, record: &FlowRecord) -> Result<(), StoreError> {
        let (at_us, kind, source, side, verdict, rules, detail) = match record {
            FlowRecord::Candidate(candidate) => candidate_row(candidate),
            FlowRecord::Resolved(resolved) => resolved_row(resolved),
            FlowRecord::Trade(report) => trade_row(report),
        };
        let fingerprint = self.settings_fingerprint.to_string();
        self.connection
            .execute(
                "INSERT INTO entry_flow_record
                 (at_us, kind, source, side, verdict, rules, settings_fingerprint, detail)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                params![
                    at_us.cast_signed(),
                    kind,
                    source,
                    side,
                    verdict,
                    rules,
                    fingerprint,
                    detail
                ],
            )
            .map(|_| ())
            .map_err(database)
    }

    fn position(&mut self, state: Option<&OpenState>) -> Result<(), StoreError> {
        use v2_execution_port::PositionStore;
        match state {
            Some(state) => self
                .slot
                .save(state)
                .map_err(|error| StoreError::Database(error.to_owned())),
            None => self.slot.clear(),
        }
    }
}
