//! Per-class storage; a pending ordinary unit is reconciled at actual completion.
use super::{cpu_wall::Tracker, distribution::Distribution};
use crate::observation_pipeline::CaptureBindingFailureReason;
use std::time::Instant;
use v2_market_observation::{DataClass, ObservationFamily as F, ObservationHeader};
pub(super) fn index(f: F) -> usize {
    usize::from(f.code() - 1)
}
pub(super) fn class(h: ObservationHeader) -> usize {
    usize::from(h.data_class == DataClass::QualityMetadata)
}
pub(super) fn limit(f: F) -> usize {
    match f {
        F::ExecutedTrade => 1_300_256,
        F::RpiDepth => 65_256,
        F::ReferencePrice | F::ForcedLiquidation => 13_512,
        F::DerivedMetric => 0,
        _ => 1024,
    }
}
pub(super) struct Work {
    pub queue: Distribution,
    pub body: Distribution,
    pub paired: Tracker,
    pub begun: u64,
    pub ended: u64,
    pub completed: u64,
    pub early: u64,
    pub interrupted: u64,
    pub burst: u64,
    pub capture_bound: u64,
    pub capture_unbound: u64,
}
impl Work {
    fn new(cap: usize) -> Self {
        Self {
            queue: Distribution::new(cap, 250_000),
            body: Distribution::new(cap, 5000),
            paired: Tracker::default(),
            begun: 0,
            ended: 0,
            completed: 0,
            early: 0,
            interrupted: 0,
            burst: 0,
            capture_bound: 0,
            capture_unbound: 0,
        }
    }
}
pub(super) struct Pending {
    pub family: F,
    pub class: usize,
    pub body: Option<u64>,
    pub guarded: bool,
    pub header: ObservationHeader,
    pub binding_seen: bool,
}
pub(super) struct Owner {
    pub rows: Vec<[Work; 2]>,
    pub pending: Option<Pending>,
    pub flags: u64,
    pub fenced: u64,
    pub unfenced: u64,
    pub unbound: Vec<(ObservationHeader, u64, Option<CaptureBindingFailureReason>)>,
}
impl Owner {
    pub fn new(rpi: bool) -> Self {
        Self {
            rows: F::ALL
                .into_iter()
                .map(|f| {
                    let selected = (f == F::RpiDepth) == rpi && f != F::DerivedMetric;
                    [
                        Work::new(if selected { limit(f) } else { 0 }),
                        Work::new(if selected && !rpi { 4096 } else { 0 }),
                    ]
                })
                .collect(),
            pending: None,
            flags: 0,
            fenced: 0,
            unfenced: 0,
            unbound: Vec::with_capacity(if rpi { 0 } else { 8192 }),
        }
    }
}
pub(super) struct Transfer {
    pub wall: Distribution,
    pub cpu: Distribution,
    pub calls: u64,
    pub allocations: u64,
    pub interrupted: u64,
    pub missing_cpu: u64,
}
impl Transfer {
    pub fn new(cap: usize) -> Self {
        Self {
            wall: Distribution::new(cap, 50_000),
            cpu: Distribution::new(cap, 250),
            calls: 0,
            allocations: 0,
            interrupted: 0,
            missing_cpu: 0,
        }
    }
}
pub(super) struct Handoffs {
    pub rows: Vec<std::sync::Mutex<Transfer>>,
    pub flags: std::sync::atomic::AtomicU64,
}
impl Handoffs {
    pub fn new() -> Self {
        Self {
            rows: F::ALL
                .into_iter()
                .map(|f| std::sync::Mutex::new(Transfer::new(limit(f))))
                .collect(),
            flags: std::sync::atomic::AtomicU64::new(0),
        }
    }
}
pub(super) fn burst(epoch: Option<&Instant>) -> bool {
    epoch.is_some_and(|e| (30_000_000..35_000_000).contains(&e.elapsed().as_micros()))
}
