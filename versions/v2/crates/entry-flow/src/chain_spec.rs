//! The whole chain over a synthetic market, in process.
//!
//! The market: the midpoint rises forty basis points in five minutes and
//! falls back in the next five, for ever. The fusion names the side of
//! each leg during its first hundred seconds and nothing otherwise; the
//! clock control trades blind. The mirror flips the market and the
//! fusion and starts one control period later, so the clock flips too.
use v2_entry_signals::Direction;
use v2_execution_economics::BookLevel;
use v2_execution_port::ShadowExecution;
use v2_operation_settings::{OperationCandidate, SharedOperationSnapshot};
use v2_risk_contracts::{RuleId, TradeSide};
use v2_risk_simulation::{ExitReason, Session, TradeReport};

use crate::{Book, Candidate, EntryFlow, FlowRecord, Instant, Source, Verdict, session_terms};

const T0: u64 = 20_796 * 86_400_000_000;
const SECOND: u64 = 1_000_000;
const MID: f64 = 100_000.0;
pub(crate) const CYCLE: u64 = 600;

fn settings(text: &str) -> SharedOperationSnapshot {
    let text = format!("direction.mode = measure\nexecution.mode = shadow\n{text}");
    OperationCandidate::parse(&text).unwrap().accept(1).unwrap()
}

/// What changes between scenarios.
#[derive(Clone, Copy)]
pub(crate) struct Market {
    pub(crate) sign: f64,
    pub(crate) spread_bps: f64,
    pub(crate) ceiling_bps: Option<f64>,
    pub(crate) seconds: u64,
    /// Settings of the scenario; the plain one asks a target of five
    /// times the cost, so that its candidates may open.
    pub(crate) keys: &'static str,
    /// Prints this far through both touches every second, if any.
    pub(crate) prints_bps: Option<f64>,
}

pub(crate) const PLAIN: Market = Market {
    sign: 1.0,
    spread_bps: 0.2,
    ceiling_bps: None,
    seconds: 20 * CYCLE,
    keys: "barriers.target_cost_multiple = 5",
    prints_bps: None,
};

pub(crate) fn run(market: Market) -> Vec<FlowRecord> {
    run_seeded(market, 0)
}

/// `run` after seeding `seed_secs` of midpoints that wiggle one basis
/// point, as a warm start would.
fn run_seeded(market: Market, seed_secs: u64) -> Vec<FlowRecord> {
    let keys = settings(market.keys);
    let start_us = if market.sign > 0.0 {
        T0
    } else {
        T0 + 60 * SECOND
    };
    let session = Session::new(session_terms(&keys.execution), start_us);
    let mut flow = EntryFlow::over(keys, ShadowExecution::new(session));
    flow.seed_mids((0..seed_secs).map(|back| {
        let wiggle = if back % 2 == 0 { 1.0001 } else { 1.0 };
        (start_us - (seed_secs - back) * SECOND, MID * wiggle)
    }));
    let mut records = Vec::new();
    for second in 0..market.seconds {
        let phase = second % CYCLE;
        let rising = phase < CYCLE / 2;
        let leg = if rising { phase } else { CYCLE - phase } as f64 / (CYCLE / 2) as f64;
        let mid = MID * (market.sign * 0.004 * leg).exp();
        let half = market.spread_bps / 2.0 / 10_000.0;
        let level = |price: f64, step: f64| {
            [0.0, 1.0, 2.0].map(|depth| BookLevel {
                price: price + step * depth,
                quantity: 50.0,
            })
        };
        let (bids, asks) = (
            level(mid * (1.0 - half), -1.0),
            level(mid * (1.0 + half), 1.0),
        );
        let book = Book {
            mid,
            spread_bps: market.spread_bps,
            age_us: 1_000,
            bids: &bids,
            asks: &asks,
        };
        let leg_side = if rising == (market.sign > 0.0) {
            Direction::Up
        } else {
            Direction::Down
        };
        let instant = Instant {
            at_us: start_us + second * SECOND,
            side: (phase % (CYCLE / 2) < 100).then_some(leg_side),
            ceiling_bps: market.ceiling_bps,
            floor_bps: market.ceiling_bps,
            channel: None,
            strength: 0.0,
            settings_fingerprint: 0,
            push: None,
            continues: None,
            picture: v2_direction_host::Picture::default(),
            thesis: None,
        };
        if let Some(through) = market.prints_bps {
            flow.traded(instant.at_us, mid * (1.0 - through / 10_000.0));
            flow.traded(instant.at_us, mid * (1.0 + through / 10_000.0));
        }
        records.extend(flow.observe(instant.at_us, Some(&book)));
        records.extend(flow.decide(&instant, &book));
    }
    records
}

pub(crate) fn candidates(records: &[FlowRecord], source: Source) -> Vec<&Candidate> {
    let mut found = Vec::new();
    for record in records {
        if let FlowRecord::Candidate(candidate) = record {
            if candidate.source == source {
                found.push(&**candidate);
            }
        }
    }
    found
}

fn trades(records: &[FlowRecord]) -> Vec<&TradeReport> {
    let mut found = Vec::new();
    for record in records {
        if let FlowRecord::Trade(report) = record {
            found.push(&**report);
        }
    }
    found
}

fn rules(candidate: &Candidate) -> Vec<RuleId> {
    match &candidate.verdict {
        Verdict::Vetoed(rules) => rules.iter().map(|(rule, _)| *rule).collect(),
        _ => Vec::new(),
    }
}

#[test]
fn a_replay_through_the_whole_chain_is_deterministic_and_costs_are_those_of_the_plan() {
    let records = run(PLAIN);
    assert_eq!(records, run(PLAIN));
    let fusion = candidates(&records, Source::Fusion);
    // Before the volatility window is covered there are no barriers.
    assert_eq!(fusion[0].verdict, Verdict::NoBarriers);
    // Without a calibrated probability Risk vetoes on net utility: the
    // veto is recorded with its rule and nothing opens.
    let uncalibrated = fusion.iter().find(|c| c.figures.is_some()).unwrap();
    assert_eq!(uncalibrated.assessment, None);
    assert_eq!(rules(uncalibrated), [RuleId::NetUtility]);
    // The control is observed, never offered.
    let clock = candidates(&records, Source::Clock);
    assert!(clock.len() > 150);
    assert!(
        clock
            .iter()
            .all(|c| matches!(c.verdict, Verdict::Observed | Verdict::NoBarriers))
    );
    // Once both samples are calibrated the fusion beats the clock, Risk
    // allows it and the shadow port opens: one position at a time.
    let opened: Vec<_> = fusion
        .iter()
        .filter(|c| c.verdict == Verdict::Opened)
        .collect();
    let closed = trades(&records);
    assert!(
        opened.len() >= 3 && closed.len() >= opened.len() - 1,
        "{}",
        opened.len()
    );
    assert!(fusion.iter().any(|c| c.verdict == Verdict::Busy));
    for (candidate, report) in opened.iter().zip(&closed) {
        let (figures, advantage) = (candidate.figures.unwrap(), candidate.advantage.unwrap());
        assert!(advantage.advantage_bps > advantage.uncertainty_bps);
        assert_eq!(report.opened_at_us, candidate.at_us);
        assert_eq!(
            (report.side, report.quantity),
            (candidate.side, figures.quantity)
        );
        // Costs are the figures of execution-economics, to the last unit.
        assert_eq!(report.entry_notional_quote, figures.entry_notional_quote);
        assert_eq!(
            report.planned_worst_loss_quote,
            figures.worst_case_loss_quote
        );
        assert_eq!(report.exit, ExitReason::Target);
        assert_eq!(report.net_quote, figures.target.net_quote);
    }
    for pair in opened.windows(2) {
        let between = closed.iter().any(|report| {
            report.opened_at_us == pair[0].at_us && report.closed_at_us <= pair[1].at_us
        });
        assert!(between, "a second position opened while the first was open");
    }
}

#[test]
fn the_mirrored_market_gives_mirrored_sides_and_the_same_results() {
    let (up, down) = (
        run(PLAIN),
        run(Market {
            sign: -1.0,
            ..PLAIN
        }),
    );
    let flip = |side: TradeSide| match side {
        TradeSide::Long => TradeSide::Short,
        TradeSide::Short => TradeSide::Long,
    };
    // Every candidate has its mirror at the same instant of its run, with
    // the other side and the same kind of verdict.
    for source in [Source::Fusion, Source::Clock] {
        let (ours, theirs) = (candidates(&up, source), candidates(&down, source));
        assert_eq!(ours.len(), theirs.len());
        for (ours, theirs) in ours.iter().zip(&theirs) {
            assert_eq!(ours.at_us - T0, theirs.at_us - T0 - 60 * SECOND);
            assert_eq!(ours.side, flip(theirs.side));
            let kind = |verdict: &Verdict| std::mem::discriminant(verdict);
            assert_eq!(kind(&ours.verdict), kind(&theirs.verdict), "{}", ours.at_us);
        }
    }
    // Every trade has its mirror: other side, same exit, equal result. A
    // rise and its mirror fall differ in simple returns by the square of
    // the move, far under a tenth of a basis point.
    let (ours, theirs) = (trades(&up), trades(&down));
    assert_eq!(ours.len(), theirs.len());
    for (ours, theirs) in ours.iter().zip(&theirs) {
        assert_eq!((ours.side, ours.exit), (flip(theirs.side), theirs.exit));
        assert_eq!(
            ours.opened_at_us - T0,
            theirs.opened_at_us - T0 - 60 * SECOND
        );
        assert!(ours.holding_us.abs_diff(theirs.holding_us) <= SECOND);
        assert!(
            (ours.net_bps - theirs.net_bps).abs() < 0.05,
            "{} {}",
            ours.net_bps,
            theirs.net_bps
        );
    }
    assert!(!trades(&up).is_empty());
}

#[test]
fn a_risk_veto_opens_nothing_and_is_recorded_with_every_rule() {
    // The same market with a spread wider than Entry Risk allows.
    let records = run(Market {
        spread_bps: 12.0,
        keys: "barriers.target_cost_multiple = 20",
        ..PLAIN
    });
    assert!(trades(&records).is_empty());
    let fusion = candidates(&records, Source::Fusion);
    assert!(fusion.iter().all(|c| c.verdict != Verdict::Opened));
    let offered: Vec<_> = fusion
        .iter()
        .map(|c| rules(c))
        .filter(|rules| !rules.is_empty())
        .collect();
    assert_eq!(
        offered.first().unwrap(),
        &[RuleId::Spread, RuleId::NetUtility]
    );
    // Every offer was vetoed on the spread, whatever else blocked it.
    assert!(offered.iter().all(|rules| rules.contains(&RuleId::Spread)));
}

#[test]
fn an_opposing_zone_closer_than_the_cost_floor_leaves_no_candidate() {
    let market = Market {
        ceiling_bps: Some(10.0),
        keys: "",
        seconds: 3 * CYCLE,
        ..PLAIN
    };
    let records = run(market);
    assert!(candidates(&records, Source::Fusion).len() > 10);
    for source in [Source::Fusion, Source::Clock] {
        let all = candidates(&records, source);
        assert!(all.iter().all(|c| c.figures.is_none()
            && matches!(c.verdict, Verdict::NoBarriers | Verdict::ZoneTooClose)));
        // Once there is volatility the refusal says why.
        assert_eq!(all.last().unwrap().verdict, Verdict::ZoneTooClose);
    }
    // A zone with room caps the target and nothing else.
    let roomy = run(Market {
        ceiling_bps: Some(21.5),
        keys: "",
        seconds: 3 * CYCLE,
        ..PLAIN
    });
    let placed = candidates(&roomy, Source::Fusion);
    let last = placed.last().unwrap().barriers.unwrap();
    assert!(
        last.target_bps <= 21.5 && last.target_bps >= 21.0,
        "{last:?}"
    );
}

#[test]
fn a_chain_seeded_by_a_warm_start_has_barriers_from_its_first_candidate() {
    let cold = run(PLAIN);
    assert_eq!(
        candidates(&cold, Source::Fusion)[0].verdict,
        Verdict::NoBarriers
    );
    let warm = run_seeded(PLAIN, 600);
    let first = candidates(&warm, Source::Fusion)[0];
    assert_ne!(first.verdict, Verdict::NoBarriers, "{first:?}");
    assert!(first.barriers.is_some());
}
