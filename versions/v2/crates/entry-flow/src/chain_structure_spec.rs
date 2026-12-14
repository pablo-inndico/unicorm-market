//! The chain places every candidate, of the fusion and of the clock
//! control alike, on the structure of the day.
use crate::chain_spec::{CYCLE, Market, PLAIN, candidates, run};
use crate::{Source, Verdict};

#[test]
fn the_stop_of_a_candidate_sits_just_beyond_the_zone_behind_it() {
    let records = run(Market {
        ceiling_bps: Some(30.0),
        keys: "",
        seconds: 3 * CYCLE,
        ..PLAIN
    });
    for source in [Source::Fusion, Source::Clock] {
        let placed: Vec<_> = candidates(&records, source)
            .into_iter()
            .filter_map(|candidate| candidate.barriers)
            .collect();
        assert!(placed.len() > 5, "{source:?}");
        // The zone is 30 bps away on both sides; the buffer is 5.
        assert!(
            placed
                .iter()
                .all(|b| b.stop_bps == 35.0 && b.target_bps <= 30.0)
        );
    }
}

#[test]
fn a_candidate_below_the_ratio_to_open_is_recorded_and_followed_but_opens_nothing() {
    use crate::FlowRecord;
    // The plain market places target 35 and stop 8 at a cost of 7:
    // (35 - 7) / (8 + 7) = 1.87, over the default of 1.5.
    let plain = run(Market {
        seconds: 6 * CYCLE,
        ..PLAIN
    });
    let strict = run(Market {
        seconds: 6 * CYCLE,
        keys: "barriers.target_cost_multiple = 5\nstructure.min_reward_risk_to_open = 2",
        ..PLAIN
    });
    let ratio = |records: &[FlowRecord]| {
        let placed = candidates(records, Source::Fusion);
        let last = placed.iter().rev().find(|c| c.barriers.is_some()).unwrap();
        last.reward_risk.unwrap()
    };
    assert!(
        {
            let rows = candidates(&plain, Source::Fusion);
            let plan = rows.iter().rev().find_map(|c| c.figures).unwrap();
            (ratio(&plain) - plan.target.net_quote / -plan.stop.net_quote).abs() < 1e-12
        },
        "{}",
        ratio(&plain)
    );
    assert_eq!(ratio(&plain), ratio(&strict));
    // Under a minimum of 2 the same candidates are placed, followed and
    // resolved, taker and resting, and none is offered to open.
    let fusion = candidates(&strict, Source::Fusion);
    let placed: Vec<_> = fusion.iter().filter(|c| c.barriers.is_some()).collect();
    assert!(placed.len() > 10);
    assert!(
        placed
            .iter()
            .all(|c| c.verdict == Verdict::RewardRiskTooLow)
    );
    let resolved = |records: &[FlowRecord]| {
        let fusion = |record: &&FlowRecord| matches!(record, FlowRecord::Resolved(path) if path.source == Source::Fusion);
        records.iter().filter(fusion).count()
    };
    assert!(resolved(&strict) > 10);
    assert_eq!(resolved(&strict), resolved(&plain));
    assert!(strict.iter().any(|r| matches!(r, FlowRecord::Passive(_))));
    assert!(!strict.iter().any(|r| matches!(r, FlowRecord::Trade(_))));
    // The control is observed whatever its ratio.
    let clock = candidates(&strict, Source::Clock);
    assert!(clock.iter().all(|c| c.verdict != Verdict::RewardRiskTooLow));
    // At the default the plain market still offers its candidates.
    let offered = candidates(&plain, Source::Fusion);
    assert!(
        offered
            .iter()
            .all(|c| c.verdict != Verdict::RewardRiskTooLow)
    );
}

fn route_candidate(
    direction: crate::Direction,
    threshold: f64,
    levels: usize,
) -> (crate::Candidate, Vec<crate::FlowRecord>) {
    use crate::{Book, EntryFlow, Instant, session_terms};
    use v2_execution_economics::BookLevel;
    use v2_execution_port::ShadowExecution;
    use v2_operation_settings::OperationCandidate;
    use v2_risk_simulation::Session;

    let keys = format!(
        "execution.mode = shadow\ndirection.mode = measure\nbarriers.min_span_secs = 1\nbarriers.min_samples = 2\nexecution.taker_fee_bps = 6\nexecution.maker_fee_bps = 1\nbarriers.target_cost_multiple = 6\nstructure.min_reward_risk_to_open = {threshold}"
    );
    let settings = OperationCandidate::parse(&keys).unwrap().accept(1).unwrap();
    let start = 1_000_000;
    let session = Session::new(session_terms(&settings.execution), start);
    let fp = settings.fingerprint();
    let mut flow = EntryFlow::over(settings, ShadowExecution::new(session));
    let depth = |sign: f64| {
        (0..levels)
            .map(|i| BookLevel {
                price: 100_000.0 + sign * (6.0 + 0.01 * i as f64),
                quantity: 0.0005,
            })
            .collect::<Vec<_>>()
    };
    let (bids, asks) = (depth(-1.), depth(1.));
    let book = Book {
        mid: 100_000.,
        spread_bps: 1.2,
        age_us: 0,
        bids: &bids,
        asks: &asks,
    };
    flow.observe(
        start,
        Some(&Book {
            mid: 99_999.99,
            ..book
        }),
    );
    let at = start + 1_000_000;
    flow.observe(at, Some(&book));
    let records = flow.decide(
        &Instant {
            at_us: at,
            side: Some(direction),
            ceiling_bps: None,
            floor_bps: None,
            channel: None,
            strength: 0.0,
            settings_fingerprint: fp,
            push: None,
            continues: None,
            picture: v2_direction_host::Picture::default(),
            thesis: None,
        },
        &book,
    );
    let candidate = candidates(&records, Source::Fusion)[0].clone();
    let mark = match direction {
        crate::Direction::Up => 101_000.,
        crate::Direction::Down => 99_000.,
    };
    let mut resolved = flow.observe(at + 1_000_000, Some(&Book { mid: mark, ..book }));
    resolved.extend(flow.interrupt_generation(at + 2_000_000));
    (candidate, resolved)
}

#[test]
fn route_net_threshold_uses_asymmetric_costs_and_still_submits_to_risk_at_equality() {
    use crate::{Direction, FlowRecord};
    for side in [Direction::Up, Direction::Down] {
        let (candidate, outcomes) = route_candidate(side, 2., 64);
        let barriers = candidate.barriers.unwrap();
        assert!(crate::reward_risk(&barriers, 7.) > 2.);
        let figures = candidate.figures.unwrap();
        assert!(figures.quantity > 50.0 * 0.0005);
        assert!(
            figures.target.impact_quote > 0.
                && figures.stop.impact_quote > figures.target.impact_quote
        );
        assert!(
            figures.target.half_spread_quote > 0.
                && figures.stop.half_spread_quote > figures.target.half_spread_quote
        );
        let close = |a: f64, b: f64| assert!((a - b).abs() < 1e-10, "{a} vs {b}");
        close(
            figures.target.entry_fee_quote,
            figures.entry_notional_quote * 0.0006,
        );
        close(
            figures.target.exit_fee_quote,
            figures.target.exit_notional_quote * 0.0001,
        );
        close(
            figures.stop.exit_fee_quote,
            figures.stop.exit_notional_quote * 0.0006,
        );
        assert!(figures.stop.net_quote < 0.);
        let rr = figures.target.net_quote / -figures.stop.net_quote;
        assert!(rr > 1. && rr < 2.);
        assert_eq!(candidate.reward_risk, Some(rr));
        assert_eq!(candidate.verdict, Verdict::RewardRiskTooLow);
        assert!(outcomes.iter().any(|r|matches!(r,FlowRecord::Resolved(p) if p.source==Source::Fusion && p.outcome==crate::PathOutcome::Target)));
        let exact = route_candidate(side, rr, 64).0;
        assert!(
            matches!(exact.verdict,Verdict::Vetoed(ref rules) if rules.iter().any(|(rule,_)| *rule==v2_risk_contracts::RuleId::NetUtility)),
            "{:?}",
            exact.verdict
        );
        let above = f64::from_bits(rr.to_bits() + 1);
        assert_eq!(
            route_candidate(side, above, 64).0.verdict,
            Verdict::RewardRiskTooLow
        );
    }
}

#[test]
fn uncovered_quantity_has_no_route_ratio_and_keeps_its_virtual_outcome() {
    for side in [crate::Direction::Up, crate::Direction::Down] {
        let (candidate, outcomes) = route_candidate(side, 1., 50);
        assert!(
            candidate.barriers.is_some()
                && candidate.figures.is_none()
                && candidate.reward_risk.is_none()
        );
        assert_eq!(
            candidate.verdict,
            Verdict::Refused(v2_execution_port::ExecutionError::PlanUnavailable(
                v2_risk_contracts::PlanBuildError::FootprintUnavailable
            ))
        );
        assert!(
            outcomes
                .iter()
                .any(|r| matches!(r,crate::FlowRecord::Resolved(p) if p.source==Source::Fusion))
        );
    }
}

#[test]
fn a_resting_order_requires_a_touch_even_when_the_taker_virtual_path_is_followed() {
    use crate::{Direction, FlowRecord};
    for side in [Direction::Up, Direction::Down] {
        for (levels, resting) in [(0, false), (1, true)] {
            let (candidate, outcomes) = route_candidate(side, 1., levels);
            assert!(candidate.barriers.is_some());
            assert!(candidate.figures.is_none());
            assert!(outcomes.iter().any(|r| {
                matches!(r, FlowRecord::Resolved(p) if p.source == Source::Fusion && p.opened_at_us == candidate.at_us)
            }));
            let observed_resting = outcomes.iter().any(|r| {
                matches!(r, FlowRecord::Passive(p) if p.order.source == Source::Fusion && p.order.placed_at_us == candidate.at_us)
            });
            assert_eq!(observed_resting, resting);
            assert_eq!(candidate.resting_placed, observed_resting);
        }
    }
}
