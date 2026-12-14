//! The actual driver censors an outage once and keeps the study running.
use super::super::sampled_driver::SampledStudyDriver;
use super::super::*;
use crate::analysis_provider::NativeOwner;
use std::sync::RwLock;
use v2_runtime_core::*;
#[path = "../learning/repair_fixture_spec.rs"]
mod world;

const S: u64 = 1_000_000;

struct Rig {
    w: world::World,
    cache: Mutex<LaneCache>,
    models: ModelRegistry,
    driver: SampledStudyDriver,
    last: u64,
}

fn authority(w: &world::World, at: u64) -> CurrentAuthority {
    CurrentAuthority {
        settings: w.s.clone(),
        source: w.market.source_state(),
        fence: w.reader.stable_fence(),
        enabled: true,
        assessed_at_us: at,
    }
}

fn rig() -> Rig {
    let mut w = world::World::new();
    let cache = Mutex::new(LaneCache::default());
    let models = ModelRegistry::new();
    let mut driver = SampledStudyDriver::new(w.s.clone(), world::START);
    let mut at = 0;
    for i in 0..=40 {
        at = w.tick(i, true);
        driver
            .poll(&cache, &authority(&w, at), &w.reader, &models, || at + 37)
            .unwrap();
    }
    assert!(driver.study.is_some(), "the fixture must anchor a study");
    let last = driver.native_at.expect("an accepted native reference");
    assert!(last <= at + 37);
    Rig {
        w,
        cache,
        models,
        driver,
        last,
    }
}

fn anchored() -> (SampledStudyDriver, u64) {
    let rig = rig();
    (rig.driver, rig.last)
}

#[test]
fn an_outage_beyond_the_watchdog_is_censored_once_and_the_study_continues() {
    let (mut driver, last) = anchored();
    let unavailable = driver.study.as_ref().unwrap().unavailable;
    let now = last + 31 * S;
    assert_eq!(driver.assess_outage(now, now), Ok(()));
    let study = driver.study.as_ref().unwrap();
    assert!(!study.terminal());
    assert!(
        study.unavailable > unavailable,
        "the opened episode must censor pending endpoints"
    );
    let censored_once = study.unavailable;
    assert_eq!(driver.assess_outage(now + S, now + S), Ok(()));
    assert_eq!(driver.study.as_ref().unwrap().unavailable, censored_once);
    assert_eq!(driver.diagnostics()["source_outages"]["episodes"], 1);
}

#[test]
fn an_outage_longer_than_fifteen_minutes_still_ends_the_study() {
    let (mut driver, last) = anchored();
    assert_eq!(driver.assess_outage(last + 31 * S, last + 31 * S), Ok(()));
    assert_eq!(
        driver.assess_outage(last + 901 * S, last + 901 * S),
        Err("SOURCE_OUTAGE_15M".to_owned())
    );
}

#[test]
fn a_stale_source_opens_an_episode_even_while_references_were_recent() {
    let (mut driver, last) = anchored();
    // The source has been unhealthy since 40 s before `last`.
    assert_eq!(driver.assess_outage(last + S, last - 40 * S), Ok(()));
    assert_eq!(driver.diagnostics()["source_outages"]["episodes"], 1);
}

/// Live stop of 2026-12-10: the loop read `now`, `poll` then read a later clock
/// and suspended the study there, and the episode opened with the older `now`.
#[test]
fn an_episode_opened_after_this_turns_poll_never_moves_the_study_clock_back() {
    let mut rig = rig();
    let now = rig.last + 31 * S;
    // The source went silent: this turn's poll suspends at its own later clock.
    let stale = authority(&rig.w, now);
    let polled = rig
        .driver
        .poll(&rig.cache, &stale, &rig.w.reader, &rig.models, || now + 37);
    assert_eq!(polled.map(|a| a.is_some()), Ok(false));
    assert_eq!(rig.driver.assess_outage(now, rig.last), Ok(()));
    let study = rig.driver.study.as_ref().unwrap();
    assert!(!study.terminal(), "one outage must not end the study");
    assert_eq!(study.clock(), Some(now + 37), "study time never goes back");
    assert_eq!(rig.driver.diagnostics()["source_outages"]["episodes"], 1);
    // The source returns: the next publication is accepted and closes the episode.
    let mut at = 0;
    for i in 41..=48 {
        at = rig.w.tick(i, true);
    }
    assert!(at > now + 37);
    let back = authority(&rig.w, at);
    rig.driver
        .poll(&rig.cache, &back, &rig.w.reader, &rig.models, || at + 37)
        .unwrap();
    assert_eq!(rig.driver.native_at, Some(at + 37));
    assert_eq!(rig.driver.assess_outage(at + 37, at + 37), Ok(()));
    assert_eq!(rig.driver.diagnostics()["source_outages"]["open_us"], 0);
    assert!(!rig.driver.study.as_ref().unwrap().terminal());
}
