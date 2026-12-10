//! One candidate followed by the exit lab: its response at each horizon,
//! the grid cells it visits, its sampled path and the seven phantom exit
//! policies. Fixed size: following a candidate never allocates.
use crate::Algorithm;
use v2_entry_signals::{
    Direction, Passage, PassageGrid, PathVisits, ResponseCurve, ResponseProbe, driftless_passage,
};
use v2_operation_settings::Horizons;
use v2_risk_contracts::TradeSide;
use v2_risk_simulation::{
    OutlookSource, OutlookView, PathSample, PathTerms, PhantomPolicy, PhantomResult, PolicyKind,
    PolicyProfile, RouteCosts,
};
use v2_runtime_core::UnixMicros;

/// Fee schedule the phantoms are costed with, in basis points.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LabFees {
    pub maker_bps: f64,
    pub taker_bps: f64,
}

/// A candidate handed to the lab when it is decided.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LabEntry {
    pub candidate_id: i64,
    pub algorithm: Algorithm,
    pub side: TradeSide,
    pub at_us: UnixMicros,
    pub mid: f64,
    pub spread_bps: f64,
    pub target_bps: f64,
    pub stop_bps: f64,
    pub sigma_bps: f64,
}

/// The path of a candidate sampled on the supervision cadence.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PathTrace {
    elapsed_ms: [u32; 128],
    return_bps: [f32; 128],
    len: u8,
}

impl PathTrace {
    pub fn len(&self) -> usize {
        usize::from(self.len)
    }
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }
    /// Elapsed milliseconds and signed return of each point.
    pub fn points(&self) -> impl Iterator<Item = (u32, f32)> + '_ {
        (0..self.len()).map(|i| (self.elapsed_ms[i], self.return_bps[i]))
    }
    fn push(&mut self, elapsed_us: u64, return_bps: f64) {
        let index = self.len();
        if index < self.elapsed_ms.len() {
            self.elapsed_ms[index] = (elapsed_us / 1_000) as u32;
            self.return_bps[index] = return_bps as f32;
            self.len += 1;
        }
    }
}

/// The estimators a followed path reads and the clocks it runs on.
pub(crate) struct Surroundings<'a> {
    pub grid: &'a PassageGrid,
    pub admitted: bool,
    pub curve: &'a mut ResponseCurve,
    pub profile: &'a PolicyProfile,
    pub horizons: &'a Horizons,
    pub cadence_us: u64,
    pub max_gap_us: u64,
    pub fees: LabFees,
}

struct Outlooks<'a> {
    grid: &'a PassageGrid,
    admitted: bool,
}

fn view(passage: &Passage, samples: f64, admitted: bool) -> OutlookView {
    OutlookView {
        target: passage.target,
        stop: passage.stop,
        timeout: passage.timeout,
        timeout_position: passage.timeout_position,
        samples,
        admitted,
    }
}

impl OutlookSource for Outlooks<'_> {
    fn prior(&self, position: f64, variance_ratio: f64) -> OutlookView {
        // Theory has no sampling error of its own; it is the control.
        view(
            &driftless_passage(position, variance_ratio),
            f64::INFINITY,
            true,
        )
    }
    fn grid(&self, position: f64, remaining: f64, variance_ratio: f64) -> OutlookView {
        let outlook = self.grid.outlook(position, remaining, variance_ratio);
        let admitted = self.admitted && outlook.supported;
        view(&outlook.passage, f64::from(outlook.samples), admitted)
    }
}

/// A candidate being followed, and what was measured once it ends.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Followed {
    pub candidate_id: i64,
    pub algorithm: Algorithm,
    pub side: TradeSide,
    /// The following was cut short: missing results are unknown.
    pub censored: bool,
    /// Result of each policy, in `PolicyKind::ALL` order.
    pub results: [Option<PhantomResult>; 7],
    /// Signed return at each response horizon.
    pub responses: [Option<f64>; 8],
    pub trace: PathTrace,
    terms: PathTerms,
    opened_at_us: UnixMicros,
    last_seen_us: UnixMicros,
    next_supervision_us: UnixMicros,
    probe: ResponseProbe,
    pub(crate) visits: PathVisits,
    /// Grid and prior predictions at the first visit of each time bin.
    pub(crate) predictions: [(Passage, Passage); 8],
    pub(crate) predicted: u8,
    phantoms: [PhantomPolicy; 7],
    pub(crate) path_done: bool,
}

impl Followed {
    pub(crate) fn open(entry: &LabEntry, fees: LabFees, horizon_us: u64) -> Self {
        let direction = match entry.side {
            TradeSide::Long => Direction::Up,
            TradeSide::Short => Direction::Down,
        };
        let terms = PathTerms {
            side: entry.side,
            entry_price: entry.mid,
            target_bps: entry.target_bps,
            stop_bps: entry.stop_bps,
            sigma_bps: entry.sigma_bps,
            horizon_us,
            entry_cost_bps: fees.taker_bps + entry.spread_bps / 2.0,
        };
        let empty = driftless_passage(0.5, 0.0);
        Self {
            candidate_id: entry.candidate_id,
            algorithm: entry.algorithm,
            side: entry.side,
            censored: false,
            results: [None; 7],
            responses: [None; 8],
            trace: PathTrace {
                elapsed_ms: [0; 128],
                return_bps: [0.0; 128],
                len: 0,
            },
            terms,
            opened_at_us: entry.at_us,
            last_seen_us: entry.at_us,
            next_supervision_us: entry.at_us,
            probe: ResponseProbe::open(direction, entry.mid, entry.at_us),
            visits: PathVisits::default(),
            predictions: [(empty, empty); 8],
            predicted: 0,
            phantoms: PolicyKind::ALL.map(|kind| PhantomPolicy::open(kind, &terms)),
            path_done: false,
        }
    }
    pub(crate) fn barriers(&self) -> (f64, f64) {
        (self.terms.target_bps, self.terms.stop_bps)
    }
    /// Notes the grid cell of the current state and, on the first visit of
    /// a time bin, what the grid and the theory predict from it.
    fn visit(&mut self, grid: &PassageGrid, return_bps: f64, elapsed_us: u64) {
        let terms = &self.terms;
        let width = terms.target_bps + terms.stop_bps;
        let remaining = 1.0 - elapsed_us as f64 / terms.horizon_us as f64;
        if self.path_done || width <= 0.0 || remaining <= 0.0 {
            return;
        }
        let position = (return_bps + terms.stop_bps) / width;
        let before = self.visits.len();
        grid.visit(&mut self.visits, position, remaining);
        let slot = usize::from(self.predicted);
        if self.visits.len() > before && slot < self.predictions.len() {
            let ratio = terms.sigma_bps * terms.sigma_bps * remaining / (width * width);
            let predicted = grid.outlook(position, remaining, ratio).passage;
            self.predictions[slot] = (predicted, driftless_passage(position, ratio));
            self.predicted += 1;
        }
    }
    /// Offers one midpoint. Returns `true` once nothing is left to follow.
    pub(crate) fn advance(
        &mut self,
        now_us: UnixMicros,
        mid: f64,
        spread_bps: f64,
        around: &mut Surroundings<'_>,
    ) -> bool {
        if now_us.saturating_sub(self.last_seen_us) > around.max_gap_us {
            // Nobody watched the gap: a barrier may have been crossed in it.
            self.censored = true;
            return true;
        }
        self.last_seen_us = now_us;
        let elapsed_us = now_us.saturating_sub(self.opened_at_us);
        let return_bps = self.terms.side.sign() * (mid / self.terms.entry_price - 1.0) * 10_000.0;
        while let Some((index, response)) = self.probe.observe(now_us, mid, around.horizons) {
            self.responses[index] = Some(response);
            around.curve.record(index, response);
        }
        let supervise = now_us >= self.next_supervision_us;
        if supervise {
            self.next_supervision_us = now_us + around.cadence_us;
            self.trace.push(elapsed_us, return_bps);
            self.visit(around.grid, return_bps, elapsed_us);
        }
        let taker_bps = around.fees.taker_bps + spread_bps / 2.0;
        let sample = PathSample {
            elapsed_us,
            return_bps,
            observable: true,
            supervise,
            costs: RouteCosts {
                target_bps: around.fees.maker_bps,
                taker_bps,
                stop_bps: taker_bps,
            },
        };
        let outlooks = Outlooks {
            grid: around.grid,
            admitted: around.admitted,
        };
        let mut open = false;
        for (phantom, result) in self.phantoms.iter_mut().zip(self.results.iter_mut()) {
            if result.is_none() {
                *result = phantom.step(&self.terms, &sample, &outlooks, around.profile);
                open |= result.is_none();
            }
        }
        let overdue = elapsed_us > self.terms.horizon_us + around.max_gap_us;
        (!open && self.path_done) || overdue
    }
}
