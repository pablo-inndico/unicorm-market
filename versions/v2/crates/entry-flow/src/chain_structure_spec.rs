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
        (ratio(&plain) - 28.0 / 15.0).abs() < 1e-9,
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
