#![cfg(test)]
use crate::{PassageGrid, PathOutcome, PathVisits, Reliability, driftless_passage};
use v2_operation_settings::PassageSettings;

fn settings() -> PassageSettings {
    PassageSettings {
        time_bins: 4,
        position_bins: 5,
        prior_strength: 10.0,
        min_cell_samples: 10,
        min_scored: 10,
        brier_tolerance: 0.0,
    }
}

/// Exact absorption probabilities of a simple random walk on a lattice of
/// `cells` steps between the barriers: the reference for the closed form.
fn lattice(position: f64, variance_ratio: f64, cells: usize) -> (f64, f64) {
    let steps = (variance_ratio * (cells * cells) as f64).round() as usize;
    let mut mass = vec![0.0f64; cells + 1];
    mass[(position * cells as f64).round() as usize] = 1.0;
    let (mut target, mut stop) = (0.0, 0.0);
    for _ in 0..steps {
        let mut next = vec![0.0f64; cells + 1];
        for index in 1..cells {
            next[index - 1] += mass[index] / 2.0;
            next[index + 1] += mass[index] / 2.0;
        }
        stop += next[0];
        target += next[cells];
        next[0] = 0.0;
        next[cells] = 0.0;
        mass = next;
    }
    (target, stop)
}

#[test]
fn the_closed_form_matches_an_exact_lattice_walk() {
    // Stop at 1 sigma, target at 1.5 sigma, full horizon: u = 0.4, w = 0.16.
    for (position, ratio) in [
        (0.4, 0.16),
        (0.5, 0.05),
        (0.8, 0.3),
        (0.1, 0.01),
        (0.9, 0.019),
    ] {
        let passage = driftless_passage(position, ratio);
        let (target, stop) = lattice(position, ratio, 200);
        assert!((passage.target - target).abs() < 4e-3, "{position} {ratio}");
        assert!((passage.stop - stop).abs() < 4e-3, "{position} {ratio}");
        let total = passage.target + passage.stop + passage.timeout;
        assert!((total - 1.0).abs() < 1e-12);
    }
}

#[test]
fn limits_symmetry_and_the_martingale_identity_hold() {
    let middle = driftless_passage(0.5, 0.2);
    assert!((middle.target - middle.stop).abs() < 1e-9);
    assert!((middle.timeout_position - 0.5).abs() < 1e-9);
    let long = driftless_passage(0.4, 50.0);
    assert!((long.target - 0.4).abs() < 1e-9 && long.timeout < 1e-9);
    let none = driftless_passage(0.4, 0.0);
    assert_eq!((none.target, none.stop, none.timeout), (0.0, 0.0, 1.0));
    assert!((none.timeout_position - 0.4).abs() < 1e-12);
    // No drift: the expected final position equals the current one.
    for (position, ratio) in [(0.3, 0.1), (0.7, 0.015), (0.2, 0.4)] {
        let p = driftless_passage(position, ratio);
        let expected = p.target + p.timeout * p.timeout_position;
        assert!((expected - position).abs() < 1e-6, "{position} {ratio}");
    }
    // The two numerical branches agree where they meet.
    let (below, above) = (
        driftless_passage(0.3, 0.019_999),
        driftless_passage(0.3, 0.020_001),
    );
    assert!((below.target - above.target).abs() < 1e-4);
    assert!((below.stop - above.stop).abs() < 1e-4);
    // Outside the barriers the outcome is already decided.
    assert_eq!(driftless_passage(1.2, 0.1).target, 1.0);
    assert_eq!(driftless_passage(-0.1, 0.1).stop, 1.0);
}

#[test]
fn an_empty_grid_answers_with_the_prior_and_supports_nothing() {
    let grid = PassageGrid::new(&settings());
    let outlook = grid.outlook(0.4, 1.0, 0.16);
    assert_eq!(outlook.passage, driftless_passage(0.4, 0.16));
    assert_eq!(outlook.samples, 0);
    assert!(!outlook.supported);
}

#[test]
fn resolved_paths_move_their_cells_and_only_their_cells() {
    let mut grid = PassageGrid::new(&settings());
    for _ in 0..10 {
        let mut visits = PathVisits::default();
        // Two samples in the first time bin: only the first one counts.
        grid.visit(&mut visits, 0.45, 0.99);
        grid.visit(&mut visits, 0.95, 0.90);
        grid.visit(&mut visits, 0.70, 0.60);
        assert_eq!(visits.len(), 2);
        grid.resolve(&visits, PathOutcome::Target, 60.0, 40.0);
    }
    let prior = driftless_passage(0.45, 0.16);
    let seen = grid.outlook(0.45, 0.99, 0.16);
    assert_eq!(seen.samples, 10);
    assert!(seen.supported);
    // Posterior mean: (10 + 10 x prior) / (10 + 10).
    assert!((seen.passage.target - (10.0 + 10.0 * prior.target) / 20.0).abs() < 1e-12);
    let total = seen.passage.target + seen.passage.stop + seen.passage.timeout;
    assert!((total - 1.0).abs() < 1e-12);
    // The cell skipped inside the first time bin learned nothing.
    assert_eq!(grid.outlook(0.95, 0.90, 0.16).samples, 0);
    assert_eq!(grid.outlook(0.70, 0.60, 0.16).samples, 10);
}

#[test]
fn timeouts_teach_where_the_path_ends_and_censored_paths_nothing() {
    let mut grid = PassageGrid::new(&settings());
    let mut visits = PathVisits::default();
    grid.visit(&mut visits, 0.5, 0.2);
    for _ in 0..10 {
        // Final return +10 bps with stop 40 and target 60: position 0.5.
        let timeout = PathOutcome::Timeout { return_bps: 10.0 };
        grid.resolve(&visits, timeout, 60.0, 40.0);
    }
    grid.resolve(&visits, PathOutcome::Censored, 60.0, 40.0);
    let outlook = grid.outlook(0.5, 0.2, 0.01);
    assert_eq!(outlook.samples, 10);
    assert!(outlook.passage.timeout > 0.9);
    assert!((outlook.passage.timeout_position - 0.5).abs() < 1e-9);
}

#[test]
fn counts_survive_a_restart() {
    let mut grid = PassageGrid::new(&settings());
    let mut visits = PathVisits::default();
    grid.visit(&mut visits, 0.3, 0.5);
    for _ in 0..12 {
        grid.resolve(&visits, PathOutcome::Stop, 60.0, 40.0);
    }
    let mut restored = PassageGrid::new(&settings());
    for (index, cell) in grid.cells() {
        assert!(restored.restore(index, cell));
    }
    assert_eq!(restored.outlook(0.3, 0.5, 0.1), grid.outlook(0.3, 0.5, 0.1));
    assert!(!restored.restore(10_000, grid.cells().next().unwrap().1));
}

#[test]
fn the_grid_is_admitted_only_while_it_scores_no_worse_than_the_prior() {
    let s = settings();
    let prior = driftless_passage(0.4, 0.16);
    let mut sharp = prior;
    (sharp.target, sharp.stop, sharp.timeout) = (0.9, 0.05, 0.05);
    let mut good = Reliability::default();
    let mut bad = Reliability::default();
    for _ in 0..9 {
        good.score(&sharp, &prior, PathOutcome::Target);
        bad.score(&sharp, &prior, PathOutcome::Stop);
    }
    assert!(!good.admitted(&s), "below min_scored nothing is admitted");
    good.score(&sharp, &prior, PathOutcome::Target);
    bad.score(&sharp, &prior, PathOutcome::Stop);
    good.score(&sharp, &prior, PathOutcome::Censored);
    assert_eq!(good.scored(), 10);
    assert!(good.admitted(&s));
    assert!(!bad.admitted(&s));
    assert!(good.grid_brier().unwrap() < good.prior_brier().unwrap());
}
