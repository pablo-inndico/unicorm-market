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

use v2_entry_flow::{LedgerRejection, LedgerStart};
use v2_execution_store::{FlowWriter, SqliteFlowLog};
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
    let Some((mut host, reader)) =
        FlowHost::start(Arc::clone(settings), now_us, None, &LedgerStart::fresh())
            .map_err(|error| io::Error::other(error.to_string()))?
    else {
        return Ok(None);
    };
    let path =
        path.ok_or_else(|| io::Error::other("execution.mode = shadow needs V2_ENTRY_FLOW_PATH"))?;
    let recovery = (Arc::clone(settings), now_us);
    let opened = SqliteFlowLog::open_bounded(path, settings);
    let (writer, ledger) = match opened {
        Ok(log) => {
            // A preview for startup status. Only Bind on the writer can authorize recovery.
            let (scope, preview) = match log.recovery_scope() {
                Ok(scope) => (scope, log.ledger(now_us)),
                Err(error) => (None, Err(error)),
            };
            let ledger = match preview {
                Ok(ledger) => {
                    if let LedgerStart::Rejected(reason) = &ledger {
                        eprintln!("Shadow recovery fenced at {}: {reason}", path.display());
                    }
                    ledger
                }
                Err(error) => {
                    eprintln!("Shadow recovery fenced at {}: {error:?}", path.display());
                    LedgerStart::Rejected(LedgerRejection::Corrupt)
                }
            };
            host.require_scope(scope, matches!(ledger, LedgerStart::Restored(_)), recovery);
            (
                FlowWriter::spawn_with_shutdown(reader.messages, log, reader.clean_shutdown)?,
                ledger,
            )
        }
        Err(error) => {
            eprintln!(
                "Shadow database unavailable at {}: {error:?}",
                path.display()
            );
            host.require_scope(None, false, recovery);
            (
                FlowWriter::unavailable(),
                LedgerStart::Rejected(LedgerRejection::Corrupt),
            )
        }
    };
    let keep = FlowKeep {
        writer,
        host: reader.counters,
        ledger,
    };
    Ok(Some((host, keep)))
}

#[cfg(test)]
#[path = "entry_flow_start_spec.rs"]
mod spec;
