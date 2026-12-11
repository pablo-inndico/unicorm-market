//! The chain places every candidate, of the fusion and of the clock
//! control alike, on the structure of the day.
use crate::chain_spec::{CYCLE, Market, PLAIN, candidates, run};
use crate::{Source, Verdict};

#[test]
fn the_stop_of_a_candidate_sits_just_beyond_the_zone_behind_it() {
    let records = run(Market {
        ceiling_bps: Some(30.0),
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
fn a_candidate_that_does_not_pay_its_risk_is_refused_with_its_own_reason() {
    let records = run(Market {
        seconds: 3 * CYCLE,
        keys: "structure.min_reward_risk = 10",
        ..PLAIN
    });
    for source in [Source::Fusion, Source::Clock] {
        let all = candidates(&records, source);
        assert!(
            all.iter()
                .all(|c| c.barriers.is_none() && c.figures.is_none())
        );
        assert_eq!(all.first().unwrap().verdict, Verdict::NoBarriers);
        assert_eq!(all.last().unwrap().verdict, Verdict::RewardRiskTooLow);
    }
}
