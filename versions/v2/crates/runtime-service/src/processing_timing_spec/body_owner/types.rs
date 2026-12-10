//! Fixed diagnostic records; no market authority or persisted configuration.
use super::super::actual_owner::{Probe, Unit};
use v2_market_observation::continuation::ContinuationInstanceId;
use v2_market_observation::positioning::top_position::quality::TopTraderPositionQualityKind;
use v2_market_observation::{ObservationFamily, ObservationHeader};

pub(crate) const BAD_SETTINGS: u32 = 1;
pub(crate) const BAD_SCOPE: u32 = 2;
pub(crate) const INCOMPLETE: u32 = 4;
pub(crate) const MISSING_CPU: u32 = 8;
pub(crate) const CLOCK: u32 = 16;
pub(crate) const OVERFLOW: u32 = 32;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Identity {
    Reported {
        request: u64,
        period_end_us: u64,
    },
    Quality {
        assessment: u64,
        kind: TopTraderPositionQualityKind,
        request: Option<u64>,
    },
    Trade {
        native_sequence: Option<u64>,
    },
}
impl Identity {
    pub(super) fn index(self) -> usize {
        match self {
            Self::Reported { .. } => 0,
            Self::Quality { .. } => 1,
            Self::Trade { .. } => 2,
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Scope {
    pub instance: ContinuationInstanceId,
    pub token: u64,
    pub before_ordinal: u64,
    pub source: (ObservationFamily, u64),
}
impl Scope {
    pub(super) fn read(probe: Probe, source: (ObservationFamily, u64)) -> Option<Self> {
        let p = probe.current?;
        if !probe.available || !matches!(p.unit, Unit::Ordinary) || p.source != Some(source) {
            return None;
        }
        Some(Self {
            instance: probe.instance?,
            token: p.token,
            before_ordinal: p.before_ordinal,
            source,
        })
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Point {
    pub at_us: u64,
    pub cpu_us: Option<u64>,
}
#[derive(Clone, Copy, Debug)]
#[repr(usize)]
pub(crate) enum Phase {
    OpenInterest,
    Rpi,
    Liquidation,
    Family,
    Reference,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Sample {
    pub witness_serial: u64,
    pub identity: Identity,
    pub header: ObservationHeader,
    pub scope: Option<Scope>,
    pub queue_us: u64,
    pub begin: Point,
    pub phases: [Option<Point>; 5],
    pub end: Option<Point>,
    pub body_wall_us: Option<u64>,
    pub enclosing_wall_us: Option<u64>,
    pub enclosing_cpu_us: Option<u64>,
    pub completed_ordinal: Option<u64>,
    pub interrupted: bool,
}
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Summary {
    pub settings_identity: (u64, u64),
    pub started: u64,
    pub ended: u64,
    pub completed: u64,
    pub parent_completed: u64,
    pub interrupted: u64,
    pub skipped: u64,
    pub flags: u32,
    pub observed: [u64; 3],
    pub complete_by_kind: [u64; 3],
    pub incomplete_by_kind: [u64; 3],
    pub pending: Option<Sample>,
    pub last_incomplete: Option<Sample>,
    pub worst_wall: [Option<Sample>; 3],
    pub worst_cpu: [Option<Sample>; 3],
    pub worst_queue: [Option<Sample>; 3],
}
#[derive(Debug)]
pub(crate) struct View {
    pub data: Option<Summary>,
    pub busy: u64,
    pub poisoned: bool,
    pub saturated: bool,
}
