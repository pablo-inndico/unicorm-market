use analysis_qualification_proof::*;
use v2_analysis_contracts::*;
use v2_market_analysis::*;
#[test]
fn downstream_reads_and_research_capture_do_not_become_online_worker_or_dispatch_lag() {
    let mut w = World::new();
    w.advance(23);
    let before = w.frame().sections.assessment.unwrap().metrics.unwrap();
    let d = w.delivery(0);
    let p = FrozenStudyProtocol::v1(
        w.native.settings.clone(),
        d.context.as_of_us,
        MAX_EVALUATION_BYTES,
    )
    .unwrap();
    let mut study = StatisticalStudy::new(p).unwrap();
    study
        .capture_origin(d.request.source.input.clone(), &d.context)
        .unwrap();
    d.handoff
        .validate(&d.request, None, None, &d.context)
        .unwrap();
    let after = w.frame().sections.assessment.unwrap().metrics.unwrap();
    assert_eq!(before, after);
    assert_eq!(after.dispatch_age_us, Some(23));
    let cache = w.cache.lock().unwrap();
    assert_eq!(after.current_us, cache.analysis_latency.current_us);
    assert_eq!(after.p50_us, cache.analysis_latency.p50_us);
    assert_eq!(after.p95_us, cache.analysis_latency.p95_us);
    assert_eq!(after.p99_us, cache.analysis_latency.p99_us);
    assert_eq!(after.max_us, cache.analysis_latency.max_us);
    assert!(after.current_us.is_some() && after.samples > 0);
}
