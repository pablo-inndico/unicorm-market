//! Every candidate with barriers is also resolved as a resting entry.
use crate::chain_spec::{CYCLE, Market, PLAIN, candidates, run};
use crate::{FlowRecord, PassiveResolved, Source};

fn passive(records: &[FlowRecord]) -> Vec<PassiveResolved> {
    let mut found = Vec::new();
    for record in records {
        if let FlowRecord::Passive(resolved) = record {
            found.push(*resolved);
        }
    }
    found
}

#[test]
fn a_resting_entry_nobody_trades_through_is_recorded_as_not_filled() {
    let records = run(Market {
        seconds: 3 * CYCLE,
        ..PLAIN
    });
    let resting = passive(&records);
    let placed = |source| {
        let all = candidates(&records, source);
        all.iter().filter(|c| c.barriers.is_some()).count()
    };
    let total = placed(Source::Fusion) + placed(Source::Clock);
    // All but those still waiting when the replay ends, 30 seconds.
    assert!(total > 20 && resting.len() + 3 >= total && resting.len() <= total);
    assert!(
        resting
            .iter()
            .all(|r| r.filled_at_us.is_none() && r.outcome.is_none())
    );
    // It rests at the touch of its side: under the mid for a long.
    let long = resting
        .iter()
        .find(|r| r.order.side == crate::Direction::Up);
    let order = long.unwrap().order;
    let candidate = candidates(&records, order.source)
        .into_iter()
        .find(|c| c.at_us == order.placed_at_us && c.barriers.is_some())
        .unwrap();
    assert!(order.limit_price < candidate.mid);
    let barriers = candidate.barriers.unwrap();
    assert_eq!(
        (order.target_bps, order.stop_bps),
        (barriers.target_bps, barriers.stop_bps)
    );
}

#[test]
fn a_resting_entry_the_market_trades_through_is_followed_to_its_outcome() {
    let records = run(Market {
        seconds: 3 * CYCLE,
        prints_bps: Some(5.0),
        ..PLAIN
    });
    let resting = passive(&records);
    assert!(resting.len() > 10);
    for resolved in &resting {
        let filled_at_us = resolved.filled_at_us.expect("traded through");
        assert!(filled_at_us > resolved.order.placed_at_us);
        assert!(filled_at_us <= resolved.order.placed_at_us + 30_000_000);
        assert!(resolved.outcome.is_some());
    }
    // The simulated position is untouched by the measurement.
    let quiet = run(Market {
        seconds: 3 * CYCLE,
        ..PLAIN
    });
    let rest = |records: &[FlowRecord]| -> Vec<FlowRecord> {
        let kept = records
            .iter()
            .filter(|r| !matches!(r, FlowRecord::Passive(_)));
        kept.cloned().collect()
    };
    assert_eq!(rest(&records), rest(&quiet));
}
