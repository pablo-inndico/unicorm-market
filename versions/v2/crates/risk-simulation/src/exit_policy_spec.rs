#![cfg(test)]
use crate::{
    OutlookSource, OutlookView, PathSample, PathTerms, PhantomExit, PhantomPolicy, PhantomResult,
    PolicyKind, PolicyProfile, RouteCosts,
};
use v2_risk_contracts::{ActionReason, TradeSide};
use v2_risk_engine::{ExtensionPolicy, Tier1Policy};

const SECOND: u64 = 1_000_000;

fn terms() -> PathTerms {
    PathTerms {
        side: TradeSide::Long,
        entry_price: 50_000.0,
        target_bps: 60.0,
        stop_bps: 40.0,
        sigma_bps: 40.0,
        horizon_us: 600 * SECOND,
        entry_cost_bps: 5.0,
    }
}

fn profile() -> PolicyProfile {
    PolicyProfile {
        tier1: Tier1Policy {
            min_hold_us: 30 * SECOND,
            materiality_exit_bps: 2.0,
            materiality_reduce_bps: 0.5,
            uncertainty_multiple: 1.0,
            persistence_evals: 3,
            reduce_fraction: 0.5,
            ratchet_trigger_fraction: Some(0.7),
            extension: Some(ExtensionPolicy {
                approach_fraction: 0.9,
                partial_fraction: 0.5,
                min_advantage_bps: 1.0,
                max_renewals: 1,
                max_total_holding_us: 1_800 * SECOND,
                renew_window_us: 5 * SECOND,
            }),
            horizon_us: 600 * SECOND,
            decision_ttl_us: 5 * SECOND,
        },
        risk_aversion: 0.0,
        trail_sigma_multiple: 0.5,
        thesis_horizon_us: Some(60 * SECOND),
        warmed: true,
    }
}

/// An outlook source that always answers the same view.
struct Fixed(OutlookView);

impl OutlookSource for Fixed {
    fn prior(&self, _: f64, _: f64) -> OutlookView {
        self.0
    }
    fn grid(&self, _: f64, _: f64, _: f64) -> OutlookView {
        self.0
    }
}

fn view(target: f64, stop: f64, admitted: bool) -> Fixed {
    Fixed(OutlookView {
        target,
        stop,
        timeout: 1.0 - target - stop,
        timeout_position: 0.4,
        samples: 400.0,
        admitted,
    })
}

/// A source whose target probability rises with the position, as a real
/// estimator's does.
struct Leaning;

impl OutlookSource for Leaning {
    fn prior(&self, position: f64, ratio: f64) -> OutlookView {
        self.grid(position, 1.0, ratio)
    }
    fn grid(&self, position: f64, _: f64, _: f64) -> OutlookView {
        let target = (position + 0.35).min(0.95);
        let stop = (1.0 - target) * 0.3;
        OutlookView {
            target,
            stop,
            timeout: 1.0 - target - stop,
            timeout_position: position,
            samples: 400.0,
            admitted: true,
        }
    }
}

fn sample(elapsed_s: u64, return_bps: f64) -> PathSample {
    PathSample {
        elapsed_us: elapsed_s * SECOND,
        return_bps,
        observable: true,
        supervise: true,
        costs: RouteCosts {
            target_bps: 2.0,
            taker_bps: 5.0,
            stop_bps: 5.0,
        },
    }
}

/// Runs one policy over `(seconds, return)` points sampled every 5 s.
fn run(kind: PolicyKind, source: &dyn OutlookSource, path: &[(u64, f64)]) -> Option<PhantomResult> {
    let (terms, profile) = (terms(), profile());
    let mut policy = PhantomPolicy::open(kind, &terms);
    path.iter()
        .find_map(|(at, r)| policy.step(&terms, &sample(*at, *r), source, &profile))
}

/// Linear walk from `from` to `to` between two instants, every 5 s.
fn leg(start_s: u64, end_s: u64, from: f64, to: f64) -> Vec<(u64, f64)> {
    let steps = (end_s - start_s) / 5;
    (0..=steps)
        .map(|i| {
            let share = i as f64 / steps as f64;
            (start_s + i * 5, from + (to - from) * share)
        })
        .collect()
}

#[test]
fn the_static_policy_closes_at_target_stop_or_deadline_with_route_costs() {
    let neutral = view(0.3, 0.3, true);
    let target = run(PolicyKind::Static, &neutral, &leg(0, 100, 0.0, 70.0)).unwrap();
    assert_eq!(target.exit, PhantomExit::Target);
    assert!((target.net_bps - (60.0 - 2.0 - 5.0)).abs() < 1e-9);
    let stop = run(PolicyKind::Static, &neutral, &leg(0, 100, 0.0, -44.0)).unwrap();
    assert_eq!(stop.exit, PhantomExit::Stop);
    // A stop is a market order: it fills at the observed price.
    assert!(stop.gross_bps <= -40.0 && stop.gross_bps >= -44.0);
    assert!((stop.net_bps - (stop.gross_bps - 5.0 - 5.0)).abs() < 1e-9);
    let flat = run(PolicyKind::Static, &neutral, &leg(0, 600, 0.0, 12.0)).unwrap();
    assert_eq!(flat.exit, PhantomExit::Deadline);
    assert_eq!(flat.elapsed_us, 600 * SECOND);
    assert!((flat.net_bps - (12.0 - 5.0 - 5.0)).abs() < 1e-9);
}

#[test]
fn the_ratchet_turns_a_round_trip_to_the_stop_into_a_break_even_close() {
    let mut path = leg(0, 200, 0.0, 50.0);
    path.extend(leg(205, 500, 50.0, -45.0));
    let neutral = view(0.3, 0.3, false);
    let held = run(PolicyKind::Static, &neutral, &path).unwrap();
    assert_eq!(held.exit, PhantomExit::Stop);
    let locked = run(PolicyKind::Ratchet, &neutral, &path).unwrap();
    assert_eq!(locked.exit, PhantomExit::Stop);
    // Break-even plus costs: entry 5 + stop 5 = +10 gross, minus one tick of
    // observed slippage along the falling leg.
    assert!(
        locked.net_bps > -2.0 && locked.net_bps <= 0.0,
        "{}",
        locked.net_bps
    );
    assert!(locked.net_bps > held.net_bps + 40.0);
    assert!(locked.elapsed_us < held.elapsed_us);
}

#[test]
fn a_trailing_stop_only_ever_tightens() {
    let mut path = leg(0, 100, 0.0, 30.0);
    path.extend(leg(105, 200, 30.0, 5.0));
    let result = run(PolicyKind::Trailing, &view(0.3, 0.3, false), &path).unwrap();
    assert_eq!(result.exit, PhantomExit::Stop);
    // Peak 30, trail 0.5 x 40 = 20: stopped near +10, not at -40.
    assert!(
        result.gross_bps <= 10.0 && result.gross_bps > 8.0,
        "{}",
        result.gross_bps
    );
}

#[test]
fn the_thesis_stop_leaves_when_the_signal_has_said_all_it_had_to_say() {
    let path = leg(0, 300, 0.0, 6.0);
    let result = run(PolicyKind::ThesisStop, &view(0.3, 0.3, false), &path).unwrap();
    assert_eq!(
        result.exit,
        PhantomExit::Economic(ActionReason::RemainingUtilityNegative)
    );
    assert_eq!(result.elapsed_us, 60 * SECOND);
    let (terms, mut profile) = (terms(), profile());
    profile.thesis_horizon_us = None;
    let mut policy = PhantomPolicy::open(PolicyKind::ThesisStop, &terms);
    let source = view(0.3, 0.3, false);
    let unknown = path
        .iter()
        .find_map(|(at, r)| policy.step(&terms, &sample(*at, *r), &source, &profile));
    assert_eq!(unknown, None, "without a measured horizon it stays static");
}

#[test]
fn a_bad_outlook_exits_after_the_hold_and_the_persistence() {
    // Stop five times as likely as the target: staying is worth far less.
    let grim = view(0.1, 0.5, true);
    let path = leg(0, 300, 0.0, 3.0);
    let result = run(PolicyKind::UtilityGrid, &grim, &path).unwrap();
    assert_eq!(
        result.exit,
        PhantomExit::Economic(ActionReason::RemainingUtilityNegative)
    );
    // Not before 30 s of holding; three agreeing evaluations were needed.
    assert_eq!(result.elapsed_us, 30 * SECOND);
    assert!((result.net_bps - (result.gross_bps - 10.0)).abs() < 1e-9);
    let prior = run(PolicyKind::UtilityPrior, &grim, &path).unwrap();
    assert_eq!(prior.exit, result.exit);
}

#[test]
fn an_unadmitted_grid_or_a_blind_sample_changes_nothing() {
    let path = leg(0, 600, 0.0, 3.0);
    let unadmitted = run(PolicyKind::UtilityGrid, &view(0.1, 0.5, false), &path).unwrap();
    assert_eq!(unadmitted.exit, PhantomExit::Deadline);
    let (terms, profile) = (terms(), profile());
    let mut policy = PhantomPolicy::open(PolicyKind::UtilityGrid, &terms);
    let grim = view(0.1, 0.5, true);
    for (at, r) in leg(0, 300, 0.0, 3.0) {
        let mut blind = sample(at, r);
        blind.observable = false;
        assert_eq!(policy.step(&terms, &blind, &grim, &profile), None);
    }
    let mut policy = PhantomPolicy::open(PolicyKind::UtilityGrid, &terms);
    for (at, r) in leg(0, 300, 0.0, 3.0) {
        let mut between = sample(at, r);
        between.supervise = false;
        assert_eq!(policy.step(&terms, &between, &grim, &profile), None);
    }
    let mut cold = profile;
    cold.warmed = false;
    let mut policy = PhantomPolicy::open(PolicyKind::UtilityGrid, &terms);
    let acted = leg(0, 300, 0.0, 3.0)
        .iter()
        .find_map(|(at, r)| policy.step(&terms, &sample(*at, *r), &grim, &cold));
    assert_eq!(acted, None, "nothing acts before the warm-up");
}

#[test]
fn a_good_outlook_holds_to_the_target() {
    let result = run(PolicyKind::UtilityGrid, &Leaning, &leg(0, 400, 0.0, 65.0)).unwrap();
    assert_eq!(result.exit, PhantomExit::Target);
}

#[test]
fn extending_banks_the_partial_and_can_no_longer_lose() {
    let bright = Leaning;
    // Through the target to +100, then all the way back.
    let mut path = leg(0, 200, 0.0, 100.0);
    path.extend(leg(205, 500, 100.0, -50.0));
    let fixed = run(PolicyKind::Static, &bright, &path).unwrap();
    assert_eq!(fixed.exit, PhantomExit::Target);
    let extended = run(PolicyKind::Extension, &bright, &path).unwrap();
    assert_eq!(extended.exit, PhantomExit::Stop);
    // Half banked at the target (+58 net of its fee); the rest trailed
    // 0.5 x 40 = 20 below the +100 peak.
    assert!(
        extended.net_bps > fixed.net_bps,
        "{} {}",
        extended.net_bps,
        fixed.net_bps
    );
    // The same extension caught by an immediate reversal still ends above
    // break-even on every part.
    let mut reversal = leg(0, 200, 0.0, 58.0);
    reversal.extend(leg(205, 500, 58.0, -50.0));
    let caught = run(PolicyKind::Extension, &bright, &reversal).unwrap();
    assert!(caught.net_bps > -2.0, "{}", caught.net_bps);
}

#[test]
fn no_policy_ever_loses_more_than_the_planned_stop_on_a_continuous_path() {
    let kinds = [
        PolicyKind::Static,
        PolicyKind::Ratchet,
        PolicyKind::Trailing,
        PolicyKind::ThesisStop,
        PolicyKind::UtilityPrior,
        PolicyKind::UtilityGrid,
        PolicyKind::Extension,
    ];
    let shapes: [Vec<(u64, f64)>; 4] = [
        leg(0, 300, 0.0, -41.0),
        [leg(0, 150, 0.0, 59.0), leg(155, 600, 59.0, -41.0)].concat(),
        [leg(0, 100, 0.0, -30.0), leg(105, 600, -30.0, 20.0)].concat(),
        [leg(0, 300, 0.0, 45.0), leg(305, 600, 45.0, -41.0)].concat(),
    ];
    for outlook in [
        view(0.1, 0.5, true),
        view(0.7, 0.1, true),
        view(0.3, 0.3, false),
    ] {
        for kind in kinds {
            for shape in &shapes {
                let result = run(kind, &outlook, shape).unwrap();
                // Stop 40 + one 5 s step of slippage + entry 5 + exit 5.
                assert!(result.net_bps >= -52.0, "{kind:?} {}", result.net_bps);
            }
        }
    }
}
