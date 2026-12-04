use analysis_qualification_proof::*;
use std::time::Instant;
use v2_analysis_contracts::{analysis_channel::*, *};
use v2_market_analysis::*;
#[test]
fn one_combined_cohort_separates_dispatch_worker_projection_and_downstream_cost() {
    let mut w = World::new();
    let p = FrozenStudyProtocol::v1(
        w.native.settings.clone(),
        w.authority.assessed_at_us,
        MAX_EVALUATION_BYTES,
    )
    .unwrap();
    let mut study = StatisticalStudy::new(p).unwrap();
    let mut driver = [0u128; 128];
    let mut projection = [0u128; 128];
    let mut downstream = [0u128; 128];
    let mut max_online = 0;
    let mut max_research = 0;
    let mut max_wire = 0;
    let mut retired = None;
    let parent = Instant::now();
    for turn in 0..128 {
        let dispatch = 7 + turn as u64 % 5 * 3;
        // This outer timer includes native fixture advancement AND the full worker call.
        let start = Instant::now();
        w.advance(dispatch);
        driver[turn] = start.elapsed().as_micros();
        if let Some(previous) = retired.take() {
            assert!(std::sync::Weak::upgrade(&previous).is_none());
        }
        let start = Instant::now();
        let d = w.delivery(0);
        study
            .capture_origin(d.request.source.input.clone(), &d.context)
            .unwrap();
        downstream[turn] = start.elapsed().as_micros();
        let start = Instant::now();
        let frame = w.frame();
        let wire = encode_analysis(&frame).unwrap();
        assert_eq!(decode_analysis(&wire).unwrap(), frame);
        projection[turn] = start.elapsed().as_micros();
        let metrics = frame
            .sections
            .assessment
            .as_ref()
            .unwrap()
            .metrics
            .as_ref()
            .unwrap();
        assert_eq!(metrics.dispatch_age_us, Some(dispatch));
        assert!(metrics.samples <= 64);
        assert_eq!(metrics.owned_bytes, w.online_bytes());
        max_online = max_online.max(w.online_bytes() + d.handoff.requested_bytes());
        max_research = max_research.max(study.requested_bytes().unwrap());
        max_wire = max_wire.max(wire.len());
        assert!(max_online <= ANALYSIS_TOTAL_BYTES);
        assert!(max_research <= MAX_EVALUATION_BYTES);
        retired = Some(std::sync::Arc::downgrade(&d.request.source));
    }
    driver.sort();
    projection.sort();
    downstream.sort();
    assert!(driver[121] < 5000 && driver[126] < 10000 && driver[127] <= 20000);
    assert!(parent.elapsed().as_secs() < 20);
    assert_eq!(study.recorded(), 128);
    assert_eq!(w.cache.lock().unwrap().metrics.deadline_misses, 0);
    println!(
        "QUALIFICATION_COHORT turns=128 depth=L2 native_plus_worker_p50_us={} native_plus_worker_p95_us={} native_plus_worker_p99_us={} native_plus_worker_max_us={} projection_p95_us={} downstream_p95_us={} online_ledger_bytes={} research_ledger_bytes={} wire_max_bytes={} wall_us={}",
        driver[63],
        driver[121],
        driver[126],
        driver[127],
        projection[121],
        downstream[121],
        max_online,
        max_research,
        max_wire,
        parent.elapsed().as_micros()
    );
}
