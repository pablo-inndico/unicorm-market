//! Exit lab: follows every decided candidate and measures, without acting,
//! what each exit policy would have done with it, how its return evolves
//! (response curve) and how first-passage odds depend on the state of the
//! path (conditional grid). The acting pipeline stays target, stop and
//! deadline; nothing here reaches Risk or a position.
use crate::exit_follow::Surroundings;
use crate::{Algorithm, Followed, LabEntry, LabFees};
use v2_entry_signals::{GridCell, PassageGrid, PathOutcome, Reliability, ResponseCurve};
use v2_operation_settings::{OperationSnapshot, SharedOperationSnapshot};
use v2_risk_contracts::TradeSide;
use v2_risk_engine::{ExtensionPolicy, Tier1Policy};
use v2_risk_simulation::PolicyProfile;
use v2_runtime_core::UnixMicros;

/// Paths followed at once before the vectors have to grow.
const CAPACITY: usize = 512;

/// The tier-1 supervision profile these operation settings describe.
pub fn tier1_policy(settings: &OperationSnapshot) -> Tier1Policy {
    let (supervision, extension) = (&settings.supervision, &settings.extension);
    let cadence_us = supervision.cadence_secs * 1_000_000;
    Tier1Policy {
        min_hold_us: supervision.min_hold_secs * 1_000_000,
        materiality_exit_bps: supervision.materiality_exit_bps,
        materiality_reduce_bps: supervision.materiality_reduce_bps,
        uncertainty_multiple: supervision.uncertainty_multiple,
        persistence_evals: supervision.persistence_evals,
        reduce_fraction: supervision.reduce_fraction,
        ratchet_trigger_fraction: Some(settings.ratchet.trigger_fraction),
        extension: Some(ExtensionPolicy {
            approach_fraction: extension.approach_fraction,
            partial_fraction: extension.partial_fraction,
            min_advantage_bps: extension.min_advantage_bps,
            max_renewals: extension.max_renewals,
            max_total_holding_us: extension.max_total_holding_secs * 1_000_000,
            renew_window_us: cadence_us,
        }),
        horizon_us: settings.barriers.horizon_secs * 1_000_000,
        decision_ttl_us: cadence_us,
    }
}

fn side_index(side: TradeSide) -> usize {
    match side {
        TradeSide::Long => 0,
        TradeSide::Short => 1,
    }
}

fn algorithm_index(algorithm: Algorithm) -> usize {
    Algorithm::ALL
        .iter()
        .position(|known| *known == algorithm)
        .unwrap_or(0)
}

/// Measurement state of the exit policies, per process.
pub struct ExitLab {
    settings: SharedOperationSnapshot,
    fees: LabFees,
    tier1: Tier1Policy,
    grids: [PassageGrid; 2],
    reliability: [Reliability; 2],
    curves: [ResponseCurve; 4],
    followed: Vec<Followed>,
    done: Vec<Followed>,
}

impl ExitLab {
    pub fn new(settings: SharedOperationSnapshot, fees: LabFees) -> Self {
        let grid = PassageGrid::new(&settings.passage);
        Self {
            tier1: tier1_policy(&settings),
            grids: [grid.clone(), grid],
            reliability: [Reliability::default(); 2],
            curves: [ResponseCurve::default(); 4],
            followed: Vec::with_capacity(CAPACITY),
            done: Vec::with_capacity(CAPACITY),
            settings,
            fees,
        }
    }
    /// Starts following a decided candidate.
    pub fn follow(&mut self, entry: &LabEntry) {
        let horizon_us = self.settings.barriers.horizon_secs * 1_000_000;
        self.followed
            .push(Followed::open(entry, self.fees, horizon_us));
    }
    /// The virtual path of a candidate ended: its visited cells learn the
    /// outcome and the predictions made along it are scored.
    pub fn resolve(&mut self, candidate_id: i64, outcome: PathOutcome) {
        let found = self
            .followed
            .iter_mut()
            .find(|f| f.candidate_id == candidate_id);
        let Some(followed) = found else {
            return;
        };
        followed.path_done = true;
        if outcome == PathOutcome::Censored {
            followed.censored = true;
            return;
        }
        let side = side_index(followed.side);
        let (target_bps, stop_bps) = followed.barriers();
        // Scored before the grid learns this outcome: no look-ahead.
        for (grid, prior) in &followed.predictions[..usize::from(followed.predicted)] {
            self.reliability[side].score(grid, prior, outcome);
        }
        self.grids[side].resolve(&followed.visits, outcome, target_bps, stop_bps);
    }
    /// Offers a fresh midpoint to every followed path. `warmed` is whether
    /// the system has the history it needs to take a dynamic decision.
    pub fn tick(&mut self, now_us: UnixMicros, mid: f64, spread_bps: f64, warmed: bool) {
        let settings = &self.settings;
        let horizons = &settings.response.horizons_secs;
        let control = self.curves[algorithm_index(Algorithm::Baseline)];
        let mut index = 0;
        while index < self.followed.len() {
            let followed = &mut self.followed[index];
            let algorithm = algorithm_index(followed.algorithm);
            let side = side_index(followed.side);
            // How long this signal has been seen to beat the clock control.
            let thesis = self.curves[algorithm]
                .information_horizon(&control, &settings.response)
                .filter(|_| followed.algorithm.tradable())
                .map(|horizon| horizons.0[horizon] * 1_000_000);
            let profile = PolicyProfile {
                tier1: self.tier1,
                risk_aversion: settings.supervision.risk_aversion,
                trail_sigma_multiple: settings.extension.trail_sigma_multiple,
                thesis_horizon_us: thesis,
                warmed,
            };
            let mut around = Surroundings {
                grid: &self.grids[side],
                admitted: self.reliability[side].admitted(&settings.passage),
                curve: &mut self.curves[algorithm],
                profile: &profile,
                horizons,
                cadence_us: settings.supervision.cadence_secs * 1_000_000,
                max_gap_us: settings.cadence.path_max_gap_secs * 1_000_000,
                fees: self.fees,
            };
            if followed.advance(now_us, mid, spread_bps, &mut around) || followed.censored {
                self.done.push(self.followed.swap_remove(index));
            } else {
                index += 1;
            }
        }
    }
    /// Paths that ended since the last call, to be persisted.
    pub fn finished(&mut self) -> std::vec::Drain<'_, Followed> {
        self.done.drain(..)
    }
    pub fn open(&self) -> usize {
        self.followed.len()
    }
    pub fn grid(&self, side: TradeSide) -> &PassageGrid {
        &self.grids[side_index(side)]
    }
    pub fn reliability(&self, side: TradeSide) -> &Reliability {
        &self.reliability[side_index(side)]
    }
    /// Whether the grid of this side may drive an economic decision.
    pub fn admitted(&self, side: TradeSide) -> bool {
        self.reliability(side).admitted(&self.settings.passage)
    }
    pub fn curve(&self, algorithm: Algorithm) -> &ResponseCurve {
        &self.curves[algorithm_index(algorithm)]
    }
    /// Restores one persisted grid cell; `false` when the index is foreign.
    pub fn restore_cell(&mut self, side: TradeSide, index: usize, cell: GridCell) -> bool {
        self.grids[side_index(side)].restore(index, cell)
    }
    pub fn restore_reliability(&mut self, side: TradeSide, reliability: Reliability) {
        self.reliability[side_index(side)] = reliability;
    }
    /// Restores one persisted response observation.
    pub fn restore_response(&mut self, algorithm: Algorithm, horizon: usize, return_bps: f64) {
        self.curves[algorithm_index(algorithm)].record(horizon, return_bps);
    }
    pub fn horizons(&self) -> v2_operation_settings::Horizons {
        self.settings.response.horizons_secs
    }
    /// Shape of the grids, persisted so a foreign shape is never restored.
    pub fn grid_shape(&self) -> (usize, usize) {
        (
            self.settings.passage.time_bins,
            self.settings.passage.position_bins,
        )
    }
}
