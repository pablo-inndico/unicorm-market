//! The results of a measurement run of the unified entry flow as plain
//! text, read from its folder without writing to it.
//!
//! A run folder holds `status.json` (the live picture), the operation
//! settings the run was started with, the direction log and the chain
//! log. This crate is a read-only adapter over those four files: the
//! stores own SQLite and the tables, and nothing here computes market or
//! domain state. It lives apart from the runtime service so that printing
//! results can never start a route, and apart from the stores so that
//! they stay libraries.
use std::fmt::Write as _;
use std::path::Path;

use v2_direction_store::SqliteDirectionLog;
use v2_execution_store::SqliteFlowLog;
use v2_operation_settings::OperationCandidate;

mod chain;
mod scores;

#[cfg(test)]
mod chain_spec;
#[cfg(test)]
mod report_spec;
#[cfg(test)]
mod scores_spec;

pub use chain::chain_section;
pub use scores::score_lines;

/// File names inside a run folder.
const STATUS: &str = "status.json";
const SETTINGS: &str = "operation.settings";
const DIRECTION_LOG: &str = "direction.sqlite";
const CHAIN_LOG: &str = "entry-flow.sqlite";

/// The whole report of the run in `folder`.
///
/// # Errors
/// When the folder is not a directory or its settings cannot be read. A
/// missing status file or log is stated in the report, not an error.
pub fn report(folder: &Path) -> Result<String, String> {
    if !folder.is_dir() {
        return Err(format!("{} is not a folder", folder.display()));
    }
    let settings = match std::fs::read_to_string(folder.join(SETTINGS)) {
        Ok(text) => OperationCandidate::parse(&text),
        Err(_) => Ok(OperationCandidate::default()),
    }
    .and_then(|candidate| candidate.accept(1))
    .map_err(|error| format!("{SETTINGS}: {error:?}"))?;
    let mut out = format!(
        "RUN {}\nsettings fingerprint {}\n",
        folder.display(),
        settings.fingerprint()
    );
    out.push_str("\n== LIVE PICTURE (status.json as last written) ==\n");
    match std::fs::read_to_string(folder.join(STATUS)) {
        Ok(text) => out.push_str(text.trim_end()),
        Err(error) => _ = write!(out, "not available: {error}"),
    }
    out.push_str("\n\n== SCOREBOARD (direction log; side against the clock control) ==\n");
    match SqliteDirectionLog::read_only(&folder.join(DIRECTION_LOG)) {
        Ok(log) => {
            let fusion = log.scoreboard(&settings);
            let tables = log.tables(&settings);
            match (fusion, tables) {
                (Ok(fusion), Ok(tables)) => out.push_str(&scores::section(&fusion, &tables)),
                (Err(error), _) | (_, Err(error)) => _ = writeln!(out, "not readable: {error:?}"),
            }
        }
        Err(error) => _ = writeln!(out, "not available: {error:?}"),
    }
    out.push_str("\n== CHAIN (chain log) ==\n");
    match SqliteFlowLog::read_rows(&folder.join(CHAIN_LOG)) {
        Ok(rows) => out.push_str(&chain_section(&rows)),
        Err(error) => _ = writeln!(out, "not available: {error:?}"),
    }
    Ok(out)
}
