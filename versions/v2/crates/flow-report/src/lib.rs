//! Read-only report of a unified entry measurement run.
//! Verified tables use one observed-time cutoff and bounded SQLite snapshots.
use std::fmt::Write as _;
use std::path::Path;

use v2_direction_host::LogRecord;
use v2_direction_store::{ReportPage, SqliteDirectionLog};
use v2_execution_store::{FlowRow, SqliteFlowLog};

mod chain;
mod chain_channel;
mod provenance;
mod scores;
mod touches;

#[cfg(test)]
mod chain_spec;
#[cfg(test)]
mod report_spec;
#[cfg(test)]
mod scores_spec;

pub use chain::chain_section;
pub use chain_channel::{channel_candidates, trades_by_entry};
pub use scores::score_lines;
pub use touches::{Touch, touch_section, touches};

const STATUS: &str = "status.json";
const SETTINGS: &str = "operation.settings";
const DIRECTION_LOG: &str = "direction.sqlite";
const CHAIN_LOG: &str = "entry-flow.sqlite";

type Page<T> = Result<ReportPage<T>, String>;

fn pages(folder: &Path, run: &provenance::Run) -> (Page<LogRecord>, Page<FlowRow>) {
    let scope = &run.scope;
    let fp = run.settings.fingerprint();
    let limit = run.settings.retention.report_rows;
    let direction = SqliteDirectionLog::read_only(&folder.join(DIRECTION_LOG));
    let pinned = direction
        .as_ref()
        .map_err(|e| format!("{DIRECTION_LOG}: {e:?}"))
        .and_then(|db| {
            db.pin_report()
                .map_err(|e| format!("{DIRECTION_LOG}: {e:?}"))
        });
    // The pinned direction snapshot and the Shadow read transaction overlap.
    // Release both before any scoreboard computation or text formatting.
    let chain = SqliteFlowLog::report_page(&folder.join(CHAIN_LOG), scope, fp, run.until, limit)
        .map_err(|e| format!("{CHAIN_LOG}: {e:?}"));
    let direction = pinned.and_then(|db| {
        db.report_page(scope, fp, run.until, limit)
            .map_err(|e| format!("{DIRECTION_LOG}: {e:?}"))
    });
    (direction, chain)
}

fn range<T: std::fmt::Display>(ends: Option<(T, T)>) -> String {
    match ends {
        Some((first, last)) => format!("{first}..{last}"),
        None => "none".to_owned(),
    }
}

fn table<T>(out: &mut String, name: &str, page: Page<T>, render: impl FnOnce(&[T]) -> String) {
    let _ = writeln!(out, "\n== {name} ==");
    match page {
        Ok(page) => {
            let c = page.coverage;
            let ids = (!page.rows.is_empty()).then_some((c.first_id, c.last_id));
            let _ = writeln!(
                out,
                "rows={} ids={} high_water_id={} observed_us={} truncated={}",
                page.rows.len(),
                range(ids),
                c.high_water_id,
                range(c.first_observed_us.zip(c.last_observed_us)),
                c.truncated
            );
            if page.rows.is_empty() {
                out.push_str(if c.high_water_id == 0 && !c.truncated {
                    "no rows yet\n"
                } else {
                    "no retained rows through the exchange cutoff\n"
                });
            } else {
                out.push_str(&render(&page.rows));
            }
        }
        Err(e) => {
            let _ = writeln!(out, "statistics unavailable: {e}");
        }
    }
}

/// Print raw status and writer counters, followed by each verified derived table.
/// An unavailable input is identified in the report beside the affected statistics.
///
/// # Errors
/// Returns an error when the supplied path is not a run directory.
pub fn report(folder: &Path) -> Result<String, String> {
    if !folder.is_dir() {
        return Err(format!("{} is not a folder", folder.display()));
    }
    let mut out = format!("RUN {}\n\n== LIVE PICTURE ==\n", folder.display());
    let status = provenance::read_text(&folder.join(STATUS)).and_then(|raw| {
        let _ = writeln!(out, "{}", raw.trim_end());
        provenance::json(STATUS, &raw)
    });
    let run = status.and_then(|status| {
        let count = |path: &str| {
            status
                .pointer(path)
                .and_then(serde_json::Value::as_u64)
                .map_or_else(|| "unavailable".into(), |v| v.to_string())
        };
        let _ = writeln!(
            out,
            "status writer counts: direction={} chain={}",
            count("/direction_records/written"),
            count("/chain/records/written")
        );
        provenance::Run::verify(folder, &status)
    });
    let run = match run {
        Ok(run) => run,
        Err(e) => {
            let _ = writeln!(out, "statistics unavailable: {e}");
            return Ok(out);
        }
    };
    let settings = &run.settings;
    let _ = writeln!(
        out,
        "scope {} | exchange cutoff {} | up to {} retained rows per table",
        run.scope, run.until, settings.retention.report_rows
    );
    let (direction, chain) = pages(folder, &run);
    table(&mut out, "SCOREBOARD", direction, |records| {
        use v2_entry_signals::PricePoint;
        let decisions: Vec<_> = records.iter().filter_map(LogRecord::decision).collect();
        let path: Vec<_> = decisions
            .iter()
            .map(|d| PricePoint {
                at_us: d.at_us,
                price: d.reference_price,
            })
            .collect();
        let fusion = v2_entry_signals::score(&decisions, &path, settings);
        let mut text =
            scores::section(&fusion, &v2_direction_host::score_tables(records, settings));
        text.push_str(&touch_section(records));
        text
    });
    table(&mut out, "CHAIN", chain, |rows| {
        let mut text = format!(
            "Hypothetical entry costs in basis points\ntaker_fee_bps={} plus half spread and depth impact\nmaker_fee_bps={} for a resting fill, crossed spread=0 and entry sweep impact=0\nResting exit costs and net return unavailable.\n",
            settings.execution.taker_fee_bps, settings.execution.maker_fee_bps
        );
        text.push_str(&chain_section(rows));
        text
    });
    Ok(out)
}
