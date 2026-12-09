//! The actual driver censors an outage once and keeps the study running.
use super::super::sampled_driver::SampledStudyDriver;
use super::super::*;
use crate::analysis_provider::NativeOwner;
use std::sync::RwLock;
use v2_runtime_core::*;
#[path = "../learning/repair_fixture_spec.rs"]
mod world;

const S: u64 = 1_000_000;

fn anchored() -> (SampledStudyDriver, u64) {
    let mut w = world::World::new();
    let cache = Mutex::new(LaneCache::default());
    let models = ModelRegistry::new();
    let mut driver = SampledStudyDriver::new(w.s.clone(), world::START);
    let mut at = 0;
    for i in 0..=40 {
        at = w.tick(i, true);
        let authority = CurrentAuthority {
            settings: w.s.clone(),
            source: w.market.source_state(),
            fence: w.reader.stable_fence(),
            enabled: true,
            assessed_at_us: at,
        };
        driver
            .poll(&cache, &authority, &w.reader, &models, || at + 37)
            .unwrap();
    }
    assert!(driver.study.is_some(), "the fixture must anchor a study");
    let last = driver.native_at.expect("an accepted native reference");
    assert!(last <= at + 37);
    (driver, last)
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
