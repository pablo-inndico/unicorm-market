//! Probabilities come only from resolved paths; the control must be beaten.
use v2_entry_signals::{Direction, PathOutcome, VirtualPath};
use v2_execution_economics::compute_figures;
use v2_operation_settings::OperationCandidate;
use v2_risk_contracts::{DepthImpact, ImpactQuery, ImpactSource, PlanFigures, TradeSide};

use crate::history::{History, Resolved, Source};
use crate::plan_terms;
use crate::terms::Placement;
use crate::utility::{ControlVerdict, assess, control_advantage};

const T0: u64 = 20_796 * 86_400_000_000;
const SECOND: u64 = 1_000_000;
const DAY: u64 = 86_400 * SECOND;
const MID: f64 = 100_000.0;

struct Fixed;
impl ImpactSource for Fixed {
    fn taker_impact(&self, _query: ImpactQuery) -> DepthImpact {
        DepthImpact::Available { quote: 0.03 }
    }
}

fn figures() -> PlanFigures {
    let keys = OperationCandidate::default().execution;
    let placement = Placement {
        side: TradeSide::Long,
        midpoint: MID,
        spread_bps: 0.2,
        target_bps: 30.0,
        stop_bps: 16.0,
    };
    compute_figures(&plan_terms(&keys, &placement), &Fixed).unwrap()
}

fn path(side: Direction, at_us: u64) -> VirtualPath {
    VirtualPath::open(side, MID, 30.0, 16.0, at_us, 600 * SECOND, 30 * SECOND)
}

/// `targets` paths of `source` that reach the target and `stops` that
/// reach the stop, all upwards candidates, resolved one after another.
fn resolved(history: &mut History, source: Source, targets: usize, stops: usize) {
    for index in 0..targets + stops {
        let at_us = T0 + index as u64 * SECOND;
        history.follow(source, Direction::Up, at_us, path(Direction::Up, at_us));
        let mid = if index < targets {
            MID * 1.0031
        } else {
            MID * 0.998
        };
        let ended = history.observe(at_us + 1, mid);
        assert_eq!(ended.len(), 1);
    }
}

#[test]
fn a_probability_is_stated_only_from_the_minimum_of_resolved_paths() {
    let keys = OperationCandidate::default().calibration;
    let mut history = History::new(&keys, DAY);
    // An open path is not an outcome.
    history.follow(Source::Fusion, Direction::Up, T0, path(Direction::Up, T0));
    assert_eq!(history.observe(T0 + SECOND, MID), []);
    assert_eq!(history.count(Source::Fusion, Direction::Up), 0);
    let ended = history.observe(T0 + 2 * SECOND, MID * 1.0031);
    let expected = Resolved {
        source: Source::Fusion,
        side: Direction::Up,
        opened_at_us: T0,
        resolved_at_us: T0 + 2 * SECOND,
        outcome: PathOutcome::Target,
    };
    assert_eq!(ended, [expected]);
    let mut history = History::new(&keys, DAY);
    resolved(&mut history, Source::Fusion, 30, 19);
    assert_eq!(history.estimate(Source::Fusion, Direction::Up), None);
    resolved(&mut history, Source::Fusion, 1, 0);
    let estimate = history.estimate(Source::Fusion, Direction::Up).unwrap();
    assert_eq!(estimate.samples, 50);
    assert!(estimate.target > estimate.stop);
    // Sources and sides do not share a sample.
    assert_eq!(history.estimate(Source::Fusion, Direction::Down), None);
    assert_eq!(history.estimate(Source::Clock, Direction::Up), None);
    // A path unobserved for too long is censored and never counted.
    history.follow(Source::Clock, Direction::Up, T0, path(Direction::Up, T0));
    let censored = history.observe(T0 + 31 * SECOND, MID);
    assert_eq!(censored[0].outcome, PathOutcome::Censored);
    assert_eq!(history.count(Source::Clock, Direction::Up), 0);
}

#[test]
fn a_candidate_must_beat_the_clock_control_by_more_than_its_uncertainty() {
    let (calibration, control) = {
        let keys = OperationCandidate::default();
        (keys.calibration, keys.control)
    };
    let figures = figures();
    let assessed = |source, targets, stops| {
        let mut history = History::new(&calibration, DAY);
        resolved(&mut history, source, targets, stops);
        assess(&figures, &history.estimate(source, Direction::Up).unwrap()).unwrap()
    };
    let (good, coin) = (
        assessed(Source::Fusion, 45, 15),
        assessed(Source::Clock, 21, 39),
    );
    assert!(good.utility.expected_bps > coin.utility.expected_bps);
    assert!(matches!(
        control_advantage(&control, &good, Some(&coin)),
        ControlVerdict::Passed(_)
    ));
    // Without a control sample there is nothing to compare with.
    let alone = control_advantage(&control, &good, None);
    assert_eq!(alone, ControlVerdict::NoControlSample);
    assert!(alone.vetoes());
    // What the control also shows is not an advantage.
    let same = control_advantage(&control, &good, Some(&good));
    assert!(matches!(same, ControlVerdict::Insufficient(_)) && same.vetoes());
    let worse = control_advantage(&control, &coin, Some(&good));
    assert!(
        matches!(worse, ControlVerdict::Insufficient(advantage) if advantage.advantage_bps < 0.0)
    );
    // Switched off, only Risk decides.
    let mut off = control;
    off.required = false;
    assert_eq!(
        control_advantage(&off, &coin, Some(&good)),
        ControlVerdict::NotRequired
    );
}

#[test]
fn an_outcome_older_than_the_memory_of_the_day_does_not_count() {
    let keys = OperationCandidate::default().calibration;
    let mut history = History::new(&keys, 3_600 * SECOND);
    // Fifty outcomes in the first fifty seconds: a probability is stated.
    resolved(&mut history, Source::Fusion, 30, 20);
    let estimate = history.estimate(Source::Fusion, Direction::Up).unwrap();
    assert_eq!(estimate.samples, 50);
    // Fifty-nine minutes later every one of them still counts.
    assert_eq!(history.observe(T0 + 3_540 * SECOND, MID), []);
    assert_eq!(history.count(Source::Fusion, Direction::Up), 50);
    // One hour and ten seconds after the start the first ten ended more
    // than an hour ago: forty are left, under the minimum sample.
    assert_eq!(history.observe(T0 + 3_610 * SECOND, MID), []);
    assert_eq!(history.count(Source::Fusion, Direction::Up), 40);
    assert_eq!(history.estimate(Source::Fusion, Direction::Up), None);
    // A new outcome counts beside those of the last hour only: by then
    // the eleventh of the old ones has left too.
    let at_us = T0 + 3_611 * SECOND;
    let late = path(Direction::Up, at_us);
    history.follow(Source::Fusion, Direction::Up, at_us, late);
    assert_eq!(history.observe(at_us + 1, MID * 1.0031).len(), 1);
    assert_eq!(history.count(Source::Fusion, Direction::Up), 39 + 1);
    // Much later nothing of that hour is left.
    assert_eq!(history.observe(T0 + 3 * 3_600 * SECOND, MID), []);
    assert_eq!(history.count(Source::Fusion, Direction::Up), 0);
}

#[test]
fn a_book_generation_break_censors_live_paths_without_a_mark_or_sample() {
    let mut h = History::new(&OperationCandidate::default().calibration, DAY);
    h.follow(Source::Fusion, Direction::Up, T0, path(Direction::Up, T0));
    let ended = h.interrupt(T0 + 1);
    assert_eq!(ended.len(), 1);
    assert_eq!(
        (ended[0].outcome, ended[0].resolved_at_us),
        (PathOutcome::Censored, T0 + 1)
    );
    assert_eq!(h.count(Source::Fusion, Direction::Up), 0);
    assert!(h.observe(T0 + 2, MID * 1.01).is_empty());
}
