//! What the decision panel shows, read from a run folder and never computed.
//!
//! The runtime writes `status.json` (`unicorm-flow-status/1`) and the chain
//! log `entry-flow.sqlite` of its run folder. This module only maps them to
//! display rows: counts of the records by their recorded fields, and each
//! closed trade beside the barriers its candidate was recorded with. No
//! side, price or outcome is derived here.
use std::path::{Path, PathBuf};

use serde_json::Value;
use v2_direction_store::SqliteDirectionLog;
use v2_execution_store::SqliteFlowLog;

use crate::decision_trace::Trace;

/// Most chain records read per refresh.
const ROWS: usize = 20_000;

/// Most direction records read per refresh: an hour at about one a second.
const RECORDS: usize = 4_000;

/// One role of the fusion with its recorded net, positive for up.
#[derive(Clone, Debug, PartialEq)]
pub struct RoleNet {
    pub name: &'static str,
    pub net: Option<f64>,
}

/// The nearest zone on one side, as recorded.
#[derive(Clone, Debug, PartialEq)]
pub struct Zone {
    pub distance_bps: f64,
    pub held: u64,
    pub broken: u64,
    /// Mean share of the hits the zone put back on its tested visits.
    pub refill_share: Option<f64>,
}

/// A count under a recorded word.
pub type Tally = Vec<(String, u64)>;

/// A closed simulated trade with the barriers its candidate recorded.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TradeRow {
    pub opened_at_us: u64,
    pub side: String,
    pub exit: String,
    pub entry_leg: String,
    pub quantity: f64,
    pub entry_price: f64,
    pub exit_price: f64,
    pub target_bps: Option<f64>,
    pub stop_bps: Option<f64>,
    pub cost_quote: f64,
    pub net_quote: f64,
}

/// Everything the decision panel draws.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DecisionBoard {
    pub folder: PathBuf,
    pub uptime_us: u64,
    pub routes: Vec<(String, String, u64)>,
    pub dropped: u64,
    pub warm_up: Vec<(String, String)>,
    pub last_call: String,
    pub last_no_trade: String,
    pub roles: Vec<RoleNet>,
    pub long_share: Option<f64>,
    pub move_state: String,
    pub ceiling: Option<Zone>,
    pub floor: Option<Zone>,
    /// The mid of the newest candidate and its exchange time.
    pub last_mid: Option<(f64, u64)>,
    pub last_event_us: u64,
    pub fusion: Tally,
    pub clock: Tally,
    pub channel: Tally,
    pub fusion_paths: Tally,
    pub clock_paths: Tally,
    pub open_position: bool,
    pub trades: Vec<TradeRow>,
    pub closed_net_quote: f64,
    pub chain_error: Option<String>,
    /// The last hour as chart points, or why it could not be read.
    pub trace: Trace,
    pub trace_error: Option<String>,
    /// The push on the band the price is visiting, as recorded.
    pub pressure: Option<v2_direction_host::PressureRow>,
    /// The tested visits of the records read, by refill.
    pub touches: crate::decision_pressure::Touches,
    /// Traded volume of the thesis window over the level of the day.
    pub volume_ratio: Option<f64>,
    /// The level map and the conviction, as recorded.
    pub picture: crate::decision_levels::Picture,
    /// The shadow positions of the run, as recorded.
    pub shadows: Vec<crate::shadows_view::ShadowRow>,
}

fn text(value: &Value, path: &str) -> String {
    value
        .pointer(path)
        .and_then(Value::as_str)
        .unwrap_or("—")
        .to_owned()
}

fn number(value: &Value, path: &str) -> Option<f64> {
    value.pointer(path).and_then(Value::as_f64)
}

fn whole(value: &Value, path: &str) -> u64 {
    value.pointer(path).and_then(Value::as_u64).unwrap_or(0)
}

fn zone(value: &Value, path: &str) -> Option<Zone> {
    Some(Zone {
        distance_bps: number(value, &format!("{path}/distance_bps"))?,
        held: whole(value, &format!("{path}/held")),
        broken: whole(value, &format!("{path}/broken")),
        refill_share: number(value, &format!("{path}/refill_share")),
    })
}

impl DecisionBoard {
    /// The board of `status`, a parsed `status.json`.
    #[must_use]
    pub fn from_status(folder: &Path, status: &Value) -> Self {
        let routes = status
            .pointer("/routes")
            .and_then(Value::as_array)
            .map(|routes| {
                routes
                    .iter()
                    .map(|route| {
                        let drops = route
                            .pointer("/queue_drops")
                            .and_then(Value::as_object)
                            .map_or(0, |drops| drops.values().filter_map(Value::as_u64).sum());
                        (text(route, "/route"), text(route, "/health"), drops)
                    })
                    .collect()
            })
            .unwrap_or_default();
        let context = |rung: usize| number(status, &format!("/live/context_nets/{rung}"));
        Self {
            folder: folder.to_path_buf(),
            uptime_us: whole(status, "/written_at_us")
                .saturating_sub(whole(status, "/process_started_us")),
            routes,
            dropped: whole(status, "/direction_records/dropped")
                + whole(status, "/chain/records/dropped"),
            warm_up: ["thesis", "context", "timing", "risk"]
                .iter()
                .map(|role| {
                    (
                        (*role).to_owned(),
                        text(status, &format!("/warm_up/{role}")),
                    )
                })
                .collect(),
            last_call: text(status, "/warm_up/last_call"),
            last_no_trade: text(status, "/live/last_no_trade"),
            roles: vec![
                RoleNet {
                    name: "Thesis 10m",
                    net: number(status, "/live/thesis_net"),
                },
                RoleNet {
                    name: "Context short",
                    net: context(0),
                },
                RoleNet {
                    name: "Context mid",
                    net: context(1),
                },
                RoleNet {
                    name: "Context long",
                    net: context(2),
                },
                RoleNet {
                    name: "Risk",
                    net: number(status, "/live/risk_net"),
                },
                RoleNet {
                    name: "Timing",
                    net: number(status, "/live/timing_net"),
                },
            ],
            long_share: number(status, "/live/long_share"),
            move_state: text(status, "/live/move_state"),
            ceiling: zone(status, "/live/ceiling"),
            floor: zone(status, "/live/floor"),
            pressure: crate::decision_pressure::pressure(status),
            picture: crate::decision_levels::Picture::of(status),
            volume_ratio: number(status, "/live/volume_ratio"),
            last_event_us: whole(status, "/last_event_exchange_us"),
            open_position: status
                .pointer("/chain/open_position")
                .and_then(Value::as_bool)
                == Some(true),
            ..Self::default()
        }
    }

    /// Reads the run folder: its status and, read-only, its chain log.
    ///
    /// # Errors
    /// Returns why `status.json` could not be read or parsed.
    pub fn read(folder: &Path) -> Result<Self, String> {
        let raw = std::fs::read_to_string(folder.join("status.json"))
            .map_err(|error| format!("status.json: {error}"))?;
        let status: Value =
            serde_json::from_str(&raw).map_err(|error| format!("status.json: {error}"))?;
        let board = Self::from_status(folder, &status);
        let scope = text(&status, "/shadow_scope");
        let fingerprint = status
            .pointer("/settings_fingerprint")
            .and_then(|value| {
                value
                    .as_str()
                    .and_then(|s| s.parse().ok())
                    .or_else(|| value.as_u64())
            })
            .unwrap_or(0);
        let until = whole(&status, "/last_event_exchange_us");
        let path = folder.join("entry-flow.sqlite");
        let (mut board, rows) =
            match SqliteFlowLog::report_page(&path, &scope, fingerprint, until, ROWS) {
                Ok(page) => {
                    let mut board = board.with_rows(&page.rows);
                    board.shadows = crate::shadows_history::journal(folder, &page.rows);
                    (board, page.rows)
                }
                Err(error) => (
                    Self {
                        chain_error: Some(format!("entry-flow.sqlite: {error:?}")),
                        ..board
                    },
                    Vec::new(),
                ),
            };
        let measured = text(&status, "/measurement_scope");
        match read_records(folder, &measured, fingerprint, until) {
            Ok(records) => {
                board.trace = Trace::new(&records, &rows);
                board.touches = crate::decision_pressure::Touches::of(&records);
            }
            Err(error) => board.trace_error = Some(error),
        }
        Ok(board)
    }
}

/// The newest direction records through `until`, read-only.
fn read_records(
    folder: &Path,
    scope: &str,
    fingerprint: u64,
    until: u64,
) -> Result<Vec<v2_direction_host::LogRecord>, String> {
    let log = SqliteDirectionLog::read_only(&folder.join("direction.sqlite"))
        .map_err(|error| format!("direction.sqlite: {error:?}"))?;
    let report = log
        .pin_report()
        .map_err(|error| format!("direction.sqlite: {error:?}"))?;
    report
        .report_page(scope, fingerprint, until, RECORDS)
        .map(|page| page.rows)
        .map_err(|error| format!("direction.sqlite: {error:?}"))
}

#[path = "decision_rows.rs"]
mod rows;

#[cfg(test)]
#[path = "decision_board_spec.rs"]
mod spec;
