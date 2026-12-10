//! NEW actual-owner driver proofs; no network and no approved-body replay.
use super::*;
use crate::analysis_provider::NativeOwner;
use std::sync::RwLock;
use v2_runtime_core::*;
#[path = "../learning/repair_fixture_spec.rs"]
mod world;
fn authority(w: &world::World, at: u64) -> CurrentAuthority {
    CurrentAuthority {
        settings: w.s.clone(),
        source: w.market.source_state(),
        fence: w.reader.stable_fence(),
        enabled: true,
        assessed_at_us: at,
    }
}
#[test]
fn sampled_stat_driver_anchors_once_delivers_c1_and_matures_despite_raw_reseeds_and_duplicate_polls()
 {
    let mut w = world::World::new();
    let cache = Mutex::new(LaneCache::default());
    let models = ModelRegistry::new();
    let mut driver = SampledStudyDriver::new(w.s.clone(), world::START);
    for i in 0..=800 {
        let at = w.tick(i, true);
        driver
            .poll(&cache, &authority(&w, at), &w.reader, &models, || at + 37)
            .unwrap();
        driver
            .poll(&cache, &authority(&w, at), &w.reader, &models, || at + 38)
            .unwrap();
    }
    let study = driver.study.as_ref().unwrap();
    assert_eq!(study.protocol().timeline().fit.start_us, world::START + 37);
    assert_eq!(
        study.observed, 801,
        "duplicate polls cannot renew native observation clocks"
    );
    assert!(Arc::ptr_eq(study.settings(), &w.s));
    assert!(
        study.inner().records().iter().any(|r| r.eligible[2]
            && matches!(
                study.inner().timeline().rows()[r.timeline_index].state,
                EvaluationLabelState::Matured(_)
            )),
        "the actual statistical driver must mature six-field C1 origins"
    );
    assert!(
        study.inner().records().len() > 700,
        "deduplication cannot starve scheduled origins"
    );
    assert!(study.qualification().is_none());
}
#[test]
fn sampled_stat_driver_refuses_a_late_anchor_without_backdating_or_waiting_for_eligibility() {
    let mut w = world::World::new();
    let at = w.tick(7, true);
    let mut d = SampledStudyDriver::new(w.s.clone(), world::START);
    assert!(
        d.poll(
            &Mutex::new(LaneCache::default()),
            &authority(&w, at),
            &w.reader,
            &ModelRegistry::new(),
            || at
        )
        .is_err()
    );
    assert!(d.study.is_none());
}
#[test]
fn sampled_stat_driver_cache_contention_returns_without_blocking_or_inventing_an_origin() {
    let mut w = world::World::new();
    let at = w.tick(0, true);
    let cache = Mutex::new(LaneCache::default());
    let _held = cache.lock().unwrap();
    let mut d = SampledStudyDriver::new(w.s.clone(), world::START);
    let started = std::time::Instant::now();
    assert_eq!(
        d.poll(
            &cache,
            &authority(&w, at),
            &w.reader,
            &ModelRegistry::new(),
            || at
        )
        .unwrap_err(),
        InputReason::Capacity
    );
    assert!(started.elapsed() < Duration::from_millis(10));
    assert!(d.study.is_none());
}

#[test]
fn sampled_stat_driver_waits_for_a_real_reference_without_waiting_for_c1_readiness() {
    let mut w = world::World::new();
    w.market.validity = BookValidity::Stale;
    let at = w.tick(0, true);
    let cache = Mutex::new(LaneCache::default());
    let models = ModelRegistry::new();
    let mut d = SampledStudyDriver::new(w.s.clone(), world::START);
    let mut a = authority(&w, at);
    a.source.validity = BookValidity::Valid;
    let first = d.poll(&cache, &a, &w.reader, &models, || at);
    assert!(
        matches!(
            first,
            Ok(None) | Err(InputReason::Capacity | InputReason::OutOfOrder)
        ),
        "an initial invalid reference is not a fatal study error: {first:?}"
    );
    assert!(d.study.is_none());
    w.market.validity = BookValidity::Valid;
    let at = w.tick(1, true);
    d.poll(&cache, &authority(&w, at), &w.reader, &models, || at)
        .unwrap();
    let study = d
        .study
        .as_ref()
        .expect("first real reference must anchor immediately");
    assert_eq!(study.protocol().timeline().fit.start_us, at);
    assert!(
        !study.inner().records()[0].eligible[2],
        "T cannot wait for C1 warmup"
    );
}

#[test]
fn sampled_stat_jitter_services_origins_without_refreshing_endpoint_observation_clocks() {
    let mut w = world::World::new();
    let cache = Mutex::new(LaneCache::default());
    let models = ModelRegistry::new();
    let mut d = SampledStudyDriver::new(w.s.clone(), world::START);
    let at = w.tick(0, true);
    d.poll(&cache, &authority(&w, at), &w.reader, &models, || at + 100)
        .unwrap();
    for i in 1..=800 {
        let at = w.tick(i, true);
        d.poll(&cache, &authority(&w, at), &w.reader, &models, || at + 99)
            .unwrap();
        d.poll(&cache, &authority(&w, at), &w.reader, &models, || at + 100)
            .unwrap();
    }
    let study = d.study.as_ref().unwrap();
    assert_eq!(
        study.inner().records().len(),
        801,
        "a publication1us before its slot must not starve that slot"
    );
    assert_eq!(
        study.observed, 801,
        "endpoint publications must still be observed only once"
    );
    let first = &study.inner().timeline().rows()[0];
    assert_eq!(
        first.endpoint.unwrap().observed_at_us,
        first.deadline_us - 1,
        "servicing an origin must never renew an existing endpoint's observation clock"
    );
    assert!(
        study.inner().records().iter().any(|r| r.eligible[2]
            && matches!(
                study.inner().timeline().rows()[r.timeline_index].state,
                EvaluationLabelState::Matured(_)
            )),
        "jittered native C1 origins must genuinely mature"
    );
}

#[test]
fn sampled_stat_anchor_completion_must_fit_the_original_startup_deadline() {
    let mut w = world::World::new();
    let at = w.tick(5, true);
    let started = world::START - 3_000_000;
    let limit = started + 30_000_000;
    let mut clocks = [limit - 1, limit, limit + 1].into_iter();
    let mut d = SampledStudyDriver::new(w.s.clone(), started);
    let result = d.poll(
        &Mutex::new(LaneCache::default()),
        &authority(&w, at),
        &w.reader,
        &ModelRegistry::new(),
        || clocks.next().expect("exact capture clock sequence"),
    );
    assert!(
        clocks.next().is_none(),
        "proof must reach all three native capture clock reads"
    );
    assert_eq!(
        result.unwrap_err(),
        InputReason::WrongScope,
        "capture completion cannot extend the registered startup window"
    );
    assert!(
        d.study.is_none(),
        "an over-deadline native read cannot backdate T"
    );
}
