//! Conditional first-passage probabilities of an open position.
//!
//! Definition: from the current state of a position (where the midpoint
//! sits between its stop and its target, and how much of the horizon is
//! left) the probability of reaching the target first, the stop first, or
//! neither before the deadline, and the expected position if it times out.
//! State: `u = (r + stop) / (target + stop)` in (0, 1) with `r` the signed
//! return since entry; `rho` the remaining share of the horizon;
//! `w = sigma_H^2 x rho / (target + stop)^2` the remaining variance in
//! units of the squared barrier width.
//! Prior (driftless Brownian motion between two absorbing barriers):
//! `P_T = u + (2 / pi) sum_n ((-1)^n / n) sin(n pi u) e^(-n^2 pi^2 w / 2)`,
//! survival `S = sum_(n odd) (4 / (n pi)) sin(n pi u) e^(-n^2 pi^2 w / 2)`,
//! `P_S = 1 - S - P_T`; for `w < 0.02` the single-barrier reflection
//! `P_T = erfc((1 - u) / sqrt(2 w))`, `P_S = erfc(u / sqrt(2 w))`. With no
//! drift the expected final position equals the current one, so the
//! expected timeout position is `(u - P_T) / S`.
//! Estimate: per cell of a `time x position` grid, the Dirichlet posterior
//! mean `(n_k + m pi_k) / (n + m)` of the outcomes of earlier paths that
//! visited the cell, with the prior probabilities `pi_k` and strength `m`.
//! Sources: Borodin and Salminen (2002), "Handbook of Brownian Motion",
//! part II 1.3 (exit from an interval); Cox and Miller (1965), "The Theory
//! of Stochastic Processes", ch. 5; triple-barrier outcomes, Lopez de Prado
//! (2018), ch. 3; Brier (1950) for the reliability score; erfc from
//! Abramowitz and Stegun 7.1.26.
//! Hypothesis: paths that stood where this position stands, with the same
//! share of time left, ended the way this one will; where few did, the
//! driftless walk is the honest answer. Validation: walk-forward (a path
//! teaches only after it resolves); the grid supports a decision only on
//! `min_cell_samples` in the cell and while its Brier score, on predictions
//! made before the outcome, is no worse than the prior's.
//! Limitations: each path counts once per time bin, but paths overlap in
//! time; the state has no flow or regime variable yet; pooled by side.
use crate::PathOutcome;
use v2_operation_settings::PassageSettings;

/// First-passage probabilities from a state; they sum to one.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Passage {
    pub target: f64,
    pub stop: f64,
    pub timeout: f64,
    /// Expected position at the deadline given a timeout: 0 at the stop,
    /// 1 at the target.
    pub timeout_position: f64,
}

/// Complementary error function, absolute error below 1.5e-7.
fn erfc(x: f64) -> f64 {
    let t = 1.0 / (1.0 + 0.327_591_1 * x);
    let poly = t
        * (0.254_829_592
            + t * (-0.284_496_736
                + t * (1.421_413_741 + t * (-1.453_152_027 + t * 1.061_405_429))));
    poly * (-x * x).exp()
}

/// Driftless Brownian first passage from `position` in (0, 1) with
/// remaining variance `variance_ratio` in squared barrier widths.
/// Allocation-free; at most 20 series terms.
pub fn driftless_passage(position: f64, variance_ratio: f64) -> Passage {
    let decided = |target: f64| Passage {
        target,
        stop: 1.0 - target,
        timeout: 0.0,
        timeout_position: target,
    };
    if position >= 1.0 {
        return decided(1.0);
    }
    if position <= 0.0 {
        return decided(0.0);
    }
    let w = variance_ratio.max(0.0);
    let (target, stop) = if w < 0.02 {
        let scale = (2.0 * w).sqrt();
        if scale == 0.0 {
            (0.0, 0.0)
        } else {
            (erfc((1.0 - position) / scale), erfc(position / scale))
        }
    } else {
        let pi = std::f64::consts::PI;
        let (mut target, mut survival) = (position, 0.0);
        for n in 1..=20u32 {
            let k = f64::from(n);
            let decay = (-k * k * pi * pi * w / 2.0).exp();
            if decay < 1e-16 {
                break;
            }
            let wave = (k * pi * position).sin() * decay / k;
            if n % 2 == 1 {
                target -= 2.0 / pi * wave;
                survival += 4.0 / pi * wave;
            } else {
                target += 2.0 / pi * wave;
            }
        }
        let target = target.clamp(0.0, 1.0);
        (target, (1.0 - survival - target).clamp(0.0, 1.0))
    };
    let timeout = (1.0 - target - stop).max(0.0);
    let timeout_position = if timeout > 1e-9 {
        ((position - target) / timeout).clamp(0.0, 1.0)
    } else {
        position
    };
    Passage {
        target,
        stop,
        timeout,
        timeout_position,
    }
}

/// Outcome counts of the paths that visited one cell.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct GridCell {
    pub targets: u32,
    pub stops: u32,
    pub timeouts: u32,
    /// Sum of the final positions of the timeouts.
    pub timeout_position_sum: f64,
}

/// The cells one path visited: its first sample in each time bin.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PathVisits {
    cells: [u16; 64],
    len: u8,
    last_time_bin: u8,
}

impl Default for PathVisits {
    fn default() -> Self {
        Self {
            cells: [0; 64],
            len: 0,
            last_time_bin: u8::MAX,
        }
    }
}

impl PathVisits {
    pub fn len(&self) -> usize {
        usize::from(self.len)
    }
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }
}

/// What the grid says about one state.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GridOutlook {
    pub passage: Passage,
    /// Resolved paths that visited the cell.
    pub samples: u32,
    /// Whether the cell holds `min_cell_samples`.
    pub supported: bool,
}

/// Empirical first-passage outcomes by remaining time and position.
#[derive(Clone, Debug, PartialEq)]
pub struct PassageGrid {
    settings: PassageSettings,
    cells: Vec<GridCell>,
}

impl PassageGrid {
    /// Allocates the grid once; nothing allocates afterwards.
    pub fn new(settings: &PassageSettings) -> Self {
        Self {
            settings: *settings,
            cells: vec![GridCell::default(); settings.time_bins * settings.position_bins],
        }
    }
    fn bins(&self, position: f64, remaining: f64) -> Option<(usize, usize)> {
        let inside = position > 0.0 && position < 1.0 && remaining > 0.0 && remaining <= 1.0;
        if !inside {
            return None;
        }
        let (times, positions) = (self.settings.time_bins, self.settings.position_bins);
        // Time bin 0 is the start of the trade (all the horizon left).
        let time = (((1.0 - remaining) * times as f64) as usize).min(times - 1);
        let place = ((position * positions as f64) as usize).min(positions - 1);
        Some((time, place))
    }
    /// Notes the state of a live path. Only the first sample of each time
    /// bin is kept, so a path teaches each bin once.
    pub fn visit(&self, visits: &mut PathVisits, position: f64, remaining: f64) {
        let Some((time, place)) = self.bins(position, remaining) else {
            return;
        };
        if visits.last_time_bin == time as u8 || visits.len() >= visits.cells.len() {
            return;
        }
        visits.last_time_bin = time as u8;
        visits.cells[visits.len()] = (time * self.settings.position_bins + place) as u16;
        visits.len += 1;
    }
    /// Teaches every visited cell the outcome of its path.
    pub fn resolve(
        &mut self,
        visits: &PathVisits,
        outcome: PathOutcome,
        target_bps: f64,
        stop_bps: f64,
    ) {
        for index in &visits.cells[..visits.len()] {
            let Some(cell) = self.cells.get_mut(usize::from(*index)) else {
                continue;
            };
            match outcome {
                PathOutcome::Target => cell.targets += 1,
                PathOutcome::Stop => cell.stops += 1,
                PathOutcome::Timeout { return_bps } => {
                    let position = (return_bps + stop_bps) / (target_bps + stop_bps);
                    cell.timeouts += 1;
                    cell.timeout_position_sum += position.clamp(0.0, 1.0);
                }
                PathOutcome::Censored => {}
            }
        }
    }
    /// Posterior-mean probabilities from a state. Outside the grid the
    /// prior answers alone. Allocation-free.
    pub fn outlook(&self, position: f64, remaining: f64, variance_ratio: f64) -> GridOutlook {
        let prior = driftless_passage(position, variance_ratio);
        let cell = self
            .bins(position, remaining)
            .map(|(time, place)| self.cells[time * self.settings.position_bins + place]);
        let Some(cell) = cell else {
            return GridOutlook {
                passage: prior,
                samples: 0,
                supported: false,
            };
        };
        let samples = cell.targets + cell.stops + cell.timeouts;
        let (n, m) = (f64::from(samples), self.settings.prior_strength);
        let posterior = |count: u32, prior: f64| (f64::from(count) + m * prior) / (n + m);
        let target = posterior(cell.targets, prior.target);
        let stop = posterior(cell.stops, prior.stop);
        let timeout_weight = f64::from(cell.timeouts) + m * prior.timeout;
        let timeout_position = if timeout_weight > 1e-9 {
            (cell.timeout_position_sum + m * prior.timeout * prior.timeout_position)
                / timeout_weight
        } else {
            prior.timeout_position
        };
        GridOutlook {
            passage: Passage {
                target,
                stop,
                timeout: (1.0 - target - stop).max(0.0),
                timeout_position,
            },
            samples,
            supported: samples as usize >= self.settings.min_cell_samples,
        }
    }
    /// Every cell with its index, for persistence.
    pub fn cells(&self) -> impl Iterator<Item = (usize, GridCell)> + '_ {
        self.cells.iter().copied().enumerate()
    }
    /// The cell at `index`, if the grid has one.
    pub fn cell(&self, index: usize) -> Option<GridCell> {
        self.cells.get(index).copied()
    }
    /// Restores one persisted cell; `false` when the index is foreign.
    pub fn restore(&mut self, index: usize, cell: GridCell) -> bool {
        match self.cells.get_mut(index) {
            Some(slot) => {
                *slot = cell;
                true
            }
            None => false,
        }
    }
}
