//! NEW calendar dispatch proof; existing fixture helpers only, no live source.
use super::*;
use crate::analysis_provider::NativeOwner;
use std::sync::RwLock;
use v2_runtime_core::*;
#[path = "../learning/repair_fixture_spec.rs"]
mod world;
#[test]
fn calendar_v3_dispatch_anchors_its_own_protocol_with_the_same_full_settings() {
    let mut w = world::World::new();
    assert!(SampledStudyDriver::for_protocol(w.s.clone(), world::START, "unknown").is_err());
    let legacy = SampledStudyDriver::new(w.s.clone(), world::START);
    assert!(legacy.study.is_none());
    let mut driver =
        SampledStudyDriver::for_protocol(w.s.clone(), world::START, CALENDAR_LIVE_STUDY_VERSION)
            .unwrap();
    assert!(
        driver.study.is_none(),
        "construction cannot open a source or invent an anchor"
    );
    let at = w.tick(0, true);
    let authority = CurrentAuthority {
        settings: w.s.clone(),
        source: w.market.source_state(),
        fence: w.reader.stable_fence(),
        enabled: true,
        assessed_at_us: at,
    };
    driver
        .poll(
            &Mutex::new(LaneCache::default()),
            &authority,
            &w.reader,
            &ModelRegistry::new(),
            || at,
        )
        .unwrap();
    let study = driver.study.as_ref().unwrap();
    assert_eq!(
        study.protocol().policy_version(),
        CALENDAR_LIVE_STUDY_VERSION
    );
    assert!(Arc::ptr_eq(study.settings(), &w.s));
    assert!(study.qualification().is_none());
}
