//! Composition of the measuring side: the direction owner, the simulation
//! chain, their logs and the status file. MEASUREMENT ONLY.
use std::io;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use v2_entry_flow::LedgerStart;
use v2_operation_settings::OperationSnapshot;

use crate::direction_log::{self, DirectionLog};
use crate::direction_owner::DirectionOwner;
use crate::entry_flow_start::{FlowKeep, start_flow};
use crate::evidence_pipeline::EvidencePipeline;
use crate::flow_status::{Publisher, Read, Sources, StatusTally, StatusWriter, intake, spawn};

/// Where the measuring side keeps what it produces; each is optional.
#[derive(Clone, Debug, Default)]
pub(crate) struct Paths {
    /// `V2_DIRECTION_LOG_PATH`: the SQLite file of the direction records.
    pub(crate) direction_log: Option<PathBuf>,
    /// `V2_ENTRY_FLOW_PATH`: the SQLite file of the simulation chain.
    pub(crate) entry_flow: Option<PathBuf>,
    /// `V2_FLOW_STATUS_PATH`: the JSON status file for monitoring.
    pub(crate) status: Option<PathBuf>,
}

impl Paths {
    pub(crate) fn from_env() -> Self {
        let path = |name| std::env::var_os(name).map(PathBuf::from);
        Self {
            direction_log: path("V2_DIRECTION_LOG_PATH"),
            entry_flow: path("V2_ENTRY_FLOW_PATH"),
            status: path("V2_FLOW_STATUS_PATH"),
        }
    }
}

/// What the composition root holds for the life of the process.
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) struct MeasureKeep {
    pub(crate) status: Option<StatusWriter>,
    pub(crate) direction_log: Option<DirectionLog>,
    pub(crate) flow: Option<FlowKeep>,
}

fn read(counter: impl Fn() -> u64 + Send + 'static) -> Read {
    Box::new(counter)
}

fn atomic<T: Send + Sync + 'static>(owner: &Arc<T>, counter: fn(&T) -> &AtomicU64) -> Read {
    let owner = Arc::clone(owner);
    read(move || counter(&owner).load(Ordering::Relaxed))
}

/// Starts the evidence pipeline with the measuring side `snapshot` asks
/// for. The chain is refused or started before any owner exists, so
/// `execution.mode = real` stops the process here.
pub(crate) fn start_measuring(
    capacity: usize,
    snapshot: &Arc<OperationSnapshot>,
    paths: &Paths,
    now_us: fn() -> u64,
) -> io::Result<(EvidencePipeline, MeasureKeep)> {
    let tally = Arc::new(StatusTally::for_run(
        snapshot,
        paths.status.as_deref(),
        paths.direction_log.as_deref(),
        paths.entry_flow.as_deref(),
    ));
    let (flow, flow_keep) = start_flow(snapshot, paths.entry_flow.as_deref(), now_us())?.unzip();
    let (owner, reader) = DirectionOwner::start(Arc::clone(snapshot)).unzip();
    let flow = flow.map(|host| host.with_tally(Arc::clone(&tally)));
    let owner = owner.map(|owner| owner.with_clock(now_us).with_flow(flow).with_tally(Arc::clone(&tally)));
    let published = reader.as_ref().map(|reader| Arc::clone(&reader.counters));
    let direction_log =
        reader.map(|reader| direction_log::keep(reader, paths.direction_log.as_deref(), snapshot));
    let status = match (&paths.status, published) {
        (Some(path), Some(published)) => {
            let written = direction_log
                .as_ref()
                .and_then(DirectionLog::writer_counters);
            let stored = |counter| {
                written
                    .as_ref()
                    .map_or_else(|| read(|| 0), |w| atomic(w, counter))
            };
            let direction = Publisher {
                published: atomic(&published, |c| &c.published),
                dropped: atomic(&published, |c| &c.dropped),
                written: stored(|c| &c.written),
                failed: stored(|c| &c.failed),
                failures: atomic(&published, |c| &c.failures),
            };
            let chain = flow_keep.as_ref().map(|keep| {
                let (host, store) = (&keep.host, keep.writer.counters());
                Publisher {
                    published: atomic(host, |c| &c.published),
                    dropped: atomic(host, |c| &c.dropped),
                    written: atomic(&store, |c| &c.written),
                    failed: atomic(&store, |c| &c.failed),
                    failures: atomic(host, |c| &c.failures),
                }
            });
            let ledger = flow_keep.as_ref().map(|keep| match &keep.ledger {
                LedgerStart::Restored(_) => "restored".to_owned(),
                LedgerStart::Rejected(reason) => reason.to_string(),
            });
            let sources = Sources {
                process_started_us: now_us(),
                settings: Arc::clone(snapshot),
                intake: intake(),
                tally,
                direction,
                rejected: Box::new(move || {
                    [&published.late, &published.duplicate, &published.foreign]
                        .map(|n| n.load(Ordering::Relaxed))
                }),
                flow: chain,
                ledger,
            };
            let period = Duration::from_micros(snapshot.execution.status_period_us);
            Some(spawn(path.clone(), period, sources, now_us)?)
        }
        _ => None,
    };
    let pipeline = EvidencePipeline::start_measuring(capacity, owner);
    let keep = MeasureKeep {
        status,
        direction_log,
        flow: flow_keep,
    };
    Ok((pipeline, keep))
}

#[cfg(test)]
#[path = "measuring_spec.rs"]
mod spec;
