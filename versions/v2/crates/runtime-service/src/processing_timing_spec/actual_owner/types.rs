//! Fixed test-only measurement data; no domain, configuration or transport authority.
//! Summary/probe scope qualifies every ordinal; scope is not repeated in each sample.
use v2_market_observation::{ObservationFamily, continuation::ContinuationInstanceId};
#[derive(Clone, Copy, Debug)]
#[repr(usize)]
pub(crate) enum Unit {
    Totals,
    Audit,
    Timer,
    Ordinary,
    Publication,
    Loss,
}
#[derive(Clone, Copy, Debug)]
pub(crate) struct Progress {
    pub token: u64,
    pub unit: Unit,
    pub source: Option<(ObservationFamily, u64)>,
    pub before_ordinal: u64,
    pub begin_us: u64,
    /// Only known adjacent units: matching completed ordinal and diagnostic token.
    /// Not an attribution of idle or descheduled time.
    pub gap_us: Option<u64>,
}
#[derive(Clone, Copy, Debug)]
pub(crate) struct Sample {
    pub progress: Progress,
    pub completed_ordinal: Option<u64>,
    pub end_us: u64,
    pub wall_us: u64,
    pub cpu_us: Option<u64>,
}
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Summary {
    pub instance: Option<ContinuationInstanceId>,
    pub started: u64,
    pub completed: [u64; 6],
    pub interrupted: u64,
    pub current: Option<Progress>,
    pub last: Option<Sample>,
    pub worst_wall: [Option<Sample>; 6],
    pub worst_cpu: [Option<Sample>; 6],
}
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Probe {
    pub instance: Option<ContinuationInstanceId>,
    pub read_begin_us: u64,
    pub read_end_us: u64,
    pub flags: u8,
    pub available: bool,
    pub current: Option<Progress>,
    pub last: Option<Sample>,
}
#[derive(Debug)]
pub(crate) struct Snapshot {
    pub available: bool,
    pub settings_identity: (u64, u64),
    pub flags: u8,
    pub missed_diagnostics: u64,
    pub summary: Option<Summary>,
}
