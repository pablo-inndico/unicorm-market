//! Start of the simulation chain for the process. MEASUREMENT ONLY.
//!
//! `execution.mode = real` stops the start with "real execution
//! disabled", whatever else the settings say. With `shadow` and the
//! direction layer measuring, the chain needs `V2_ENTRY_FLOW_PATH`: the
//! SQLite file where its records and its open position are kept. A
//! position a previous process left open there is resumed, and the
//! limit ledger is replayed from its closes; a ledger that cannot be
//! trusted leaves both breakers blocking and the reason on stderr.
use std::io;
use std::path::Path;
use std::sync::Arc;

use v2_entry_flow::LedgerStart;
use v2_execution_store::{FlowWriter, SqliteFlowLog, spawn};
use v2_operation_settings::OperationSnapshot;

use crate::entry_flow_host::{FlowCounters, FlowHost};

/// What keeps the records of the chain: the writer and the counters of
/// the host. Held by the composition root for the life of the process.
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) struct FlowKeep {
    pub(crate) writer: FlowWriter,
    pub(crate) host: Arc<FlowCounters>,
    /// How the limit ledger started: replayed, or rejected and why.
    pub(crate) ledger: LedgerStart,
}

/// The host of the chain and what keeps its records; `None` unless both
/// modes ask for it.
pub(crate) fn start_flow(
    settings: &Arc<OperationSnapshot>,
    path: Option<&Path>,
    now_us: u64,
) -> io::Result<Option<(FlowHost, FlowKeep)>> {
    // Refused, or not asked for, before any file is touched.
    let asked = FlowHost::start(Arc::clone(settings), now_us, None, &LedgerStart::fresh())
        .map_err(|error| io::Error::other(error.to_string()))?;
    if asked.is_none() {
        return Ok(None);
    }
    let path =
        path.ok_or_else(|| io::Error::other("execution.mode = shadow needs V2_ENTRY_FLOW_PATH"))?;
    let refused = |error| io::Error::other(format!("entry flow {}: {error:?}", path.display()));
    let log = SqliteFlowLog::open(path, settings.fingerprint()).map_err(refused)?;
    let resumed = log.open_position().map_err(refused)?;
    let ledger = log.ledger(now_us).map_err(refused)?;
    if let LedgerStart::Rejected(reason) = &ledger {
        // Not replaced by an empty ledger: both breakers keep blocking.
        eprintln!(
            "entry flow {}: {reason}; no position will open",
            path.display()
        );
    }
    let started = FlowHost::start(Arc::clone(settings), now_us, resumed.as_ref(), &ledger);
    let Some((host, reader)) = started.map_err(|error| io::Error::other(error.to_string()))? else {
        return Ok(None);
    };
    let keep = FlowKeep {
        writer: spawn(reader.messages, log)?,
        host: reader.counters,
        ledger,
    };
    Ok(Some((host, keep)))
}

#[cfg(test)]
#[path = "entry_flow_start_spec.rs"]
mod spec;
