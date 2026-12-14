use super::*;
use crate::fixture::Harness;
use std::sync::{Arc, Mutex};
use v2_analysis_contracts::*;

#[test]
fn liquidity_owner_must_match_current_canonical_generation() {
    let mut h = Harness::new();
    let mut i = h.warm();
    Arc::make_mut(&mut i.market).source_generation += 1;
    let cache = Arc::new(Mutex::new(cache::LaneCache::default()));
    let mut lane = composition::CompositionLane::new(cache.clone(), h.reader.clone());
    let a = h.authority(&i);
    lane.tick(lane::Capture::Input(i), h.now, || Some(a.clone()));
    let c = cache.lock().unwrap();
    let r = c.analytical(&a, h.now).unwrap();
    assert_eq!(r.thesis.evidence[5].reason, InputReason::GenerationChanged);
    assert_eq!(
        r.input
            .evidence
            .as_ref()
            .unwrap()
            .liquidity
            .as_ref()
            .unwrap()
            .current
            .current
            .generation,
        1,
        "never relabel old native input"
    );
}

#[test]
fn staged_book_does_not_publish_fields_before_aggregate_commit() {
    let mut h = Harness::new();
    let i = h.warm();
    let cache = Arc::new(Mutex::new(cache::LaneCache::default()));
    let mut lane = composition::CompositionLane::new(cache.clone(), h.reader.clone());
    let a = h.authority(&i);
    lane.tick_with(
        lane::Capture::Input(i),
        h.now,
        |input, context| {
            let c = cache.lock().unwrap();
            assert!(
                c.settings.is_none(),
                "only revocation/inflight state may change before commit"
            );
            assert_eq!(c.status, "DISABLED");
            assert!(c.running_since_us.is_some());
            drop(c);
            v2_market_analysis::compose_unadmitted(input, context)
        },
        || 1,
        || Some(a),
    );
    assert!(cache.lock().unwrap().analysis.is_some());
}

#[test]
fn combined_budget_failure_releases_book_owner_and_cached_book() {
    let mut h = Harness::new();
    let i = h.warm();
    let cache = Arc::new(Mutex::new(cache::LaneCache::default()));
    let mut lane = composition::CompositionLane::new(cache.clone(), h.reader.clone());
    let a = h.authority(&i);
    lane.tick(lane::Capture::Input(i.clone()), h.now, || Some(a));
    // Substitute only the accounted book-owner size, not data or old formula logic.
    cache.lock().unwrap().metrics.owned_bytes =
        ANALYSIS_TOTAL_BYTES - analysis_provider::SOURCE_RESERVE_BYTES / 2;
    h.owner.begin();
    h.owner.finish(&h.stage, h.now, true);
    let mut a = h.authority(&i);
    a.assessed_at_us = h.now + 1;
    lane.tick(lane::Capture::Input(i), h.now + 1, || Some(a));
    let c = cache.lock().unwrap();
    assert_eq!(c.analysis_status, "BUDGET");
    assert!(c.analysis.is_none());
    assert!(c.snapshot.is_none());
    assert!(
        c.metrics.owned_bytes + analysis_provider::SOURCE_RESERVE_BYTES <= ANALYSIS_TOTAL_BYTES
    );
    assert!(c.analysis_owned_bytes <= ANALYSIS_TOTAL_BYTES);
}
