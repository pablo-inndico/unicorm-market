//! NEW proofs: one future-stamped native read is excluded; it never ends the study.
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
fn anchored(
    w: &mut world::World,
    cache: &Mutex<LaneCache>,
    m: &ModelRegistry,
) -> SampledStudyDriver {
    let mut d = SampledStudyDriver::new(w.s.clone(), world::START);
    for i in 0..=3 {
        let at = w.tick(i, true);
        d.poll(cache, &authority(w, at), &w.reader, m, || at + 10)
            .unwrap();
    }
    assert!(d.study.as_ref().is_some_and(|s| !s.terminal()));
    d
}
#[test]
fn future_stamped_reference_is_excluded_and_the_next_publication_is_accepted() {
    let mut w = world::World::new();
    let (cache, models) = (Mutex::new(LaneCache::default()), ModelRegistry::new());
    let mut d = anchored(&mut w, &cache, &models);
    // Exchange event time leads local calculation: the publication is not causal.
    let at = w.tick_with_exchange_lead(4, true, 1_000);
    let result = d.poll(&cache, &authority(&w, at), &w.reader, &models, || at + 10);
    assert!(
        result.is_ok(),
        "one future-stamped read must not end the study: {result:?}"
    );
    let s = d.study.as_ref().unwrap();
    assert!(!s.terminal());
    assert_eq!(
        d.native_at,
        Some(world::START + 3 * 5_000_000 + 10),
        "never accepted"
    );
    let diagnostics = d.diagnostics();
    assert_eq!(diagnostics["future_input_excluded"], 1);
    assert_eq!(diagnostics["last_fault"], "STUDY_REFERENCE_FUTURE_INPUT");
    let at = w.tick(5, true);
    d.poll(&cache, &authority(&w, at), &w.reader, &models, || at + 10)
        .unwrap();
    assert_eq!(
        d.native_at,
        Some(at + 10),
        "the next causal publication is accepted"
    );
    assert!(!d.study.as_ref().unwrap().terminal());
}
#[test]
fn publication_ahead_of_the_reader_clock_is_skipped_without_moving_study_time_back() {
    let mut w = world::World::new();
    let (cache, models) = (Mutex::new(LaneCache::default()), ModelRegistry::new());
    let mut d = anchored(&mut w, &cache, &models);
    let before = d
        .study
        .as_ref()
        .unwrap()
        .inner()
        .timeline()
        .clock()
        .unwrap();
    let at = w.tick(4, true);
    // The producer stamped publication time `at`; this reader completes earlier.
    let mut a = authority(&w, at - 20);
    a.source.received_at_us = at - 30; // canonical book is fresh for this reader
    let result = d.poll(&cache, &a, &w.reader, &models, || at - 10);
    assert!(matches!(result, Ok(None)), "{result:?}");
    let s = d.study.as_ref().unwrap();
    assert!(!s.terminal());
    assert!(
        s.inner().timeline().clock().unwrap() >= before,
        "study time never regresses"
    );
    let diagnostics = d.diagnostics();
    assert_eq!(diagnostics["future_input_excluded"], 1);
    assert_eq!(diagnostics["last_fault"], "NATIVE_CAPTURE_FUTURE_INPUT");
    let at = w.tick(5, true);
    d.poll(&cache, &authority(&w, at), &w.reader, &models, || at + 10)
        .unwrap();
    assert_eq!(d.native_at, Some(at + 10));
}
#[test]
fn reader_clock_before_the_authority_read_is_skipped_not_fatal() {
    let mut w = world::World::new();
    let (cache, models) = (Mutex::new(LaneCache::default()), ModelRegistry::new());
    let mut d = anchored(&mut w, &cache, &models);
    let at = w.tick(4, true);
    let result = d.poll(&cache, &authority(&w, at + 20), &w.reader, &models, || {
        at + 10
    });
    assert!(matches!(result, Ok(None)), "{result:?}");
    assert!(!d.study.as_ref().unwrap().terminal());
    assert_eq!(d.diagnostics()["last_fault"], "AUTHORITY_CLOCK_AHEAD");
}
#[test]
fn context_epoch_change_excludes_one_read_then_a_new_series_continues() {
    let mut w = world::World::new();
    let (cache, models) = (Mutex::new(LaneCache::default()), ModelRegistry::new());
    let mut d = anchored(&mut w, &cache, &models);
    // A missed Context sample opens a new sampled series epoch.
    w.tick(4, false);
    let at = w.tick(5, true);
    let result = d.poll(&cache, &authority(&w, at), &w.reader, &models, || at + 10);
    assert!(
        result.is_ok(),
        "one generation change must not end the study: {result:?}"
    );
    let diagnostics = d.diagnostics();
    assert_eq!(diagnostics["generation_changed_excluded"], 1);
    assert_eq!(
        diagnostics["last_fault"],
        "STUDY_REFERENCE_GENERATION_CHANGED"
    );
    let at = w.tick(6, true);
    d.poll(&cache, &authority(&w, at), &w.reader, &models, || at + 10)
        .unwrap();
    assert_eq!(d.native_at, Some(at + 10), "the new series is accepted");
    let s = d.study.as_ref().unwrap();
    assert!(!s.terminal());
    let rows = s.inner().timeline().rows();
    assert!(
        s.inner()
            .records()
            .iter()
            .all(|r| rows[r.timeline_index].origin.sequence != 110),
        "the excluded read never becomes an origin"
    );
    assert!(
        rows.iter()
            .filter(|r| r.origin.generation == 1)
            .all(|r| r.state != EvaluationLabelState::Pending),
        "old-series labels cannot mature on the new series"
    );
}
