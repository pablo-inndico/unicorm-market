//! NEW contention/invalid-publication proofs with actual native owners, no network.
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
fn native_reference_acceptance_busy_state_does_not_starve_real_c1_or_horizon_maturity() {
    let mut w = world::World::new();
    let cache = Mutex::new(LaneCache::default());
    let models = ModelRegistry::new();
    let mut d = SampledStudyDriver::new(w.s.clone(), world::START);
    let at = w.tick(0, true);
    d.poll(&cache, &authority(&w, at), &w.reader, &models, || at)
        .unwrap();
    for i in 1..=880 {
        let at = w.tick(i, true);
        d.authority_busy(at + 1).unwrap();
        d.poll(&cache, &authority(&w, at), &w.reader, &models, || at + 2)
            .unwrap();
    }
    let s = d.study.as_ref().unwrap();
    assert_eq!(
        s.observed, 881,
        "busy observer retries must not keep the receive floor ahead of native prices"
    );
    assert!(Arc::ptr_eq(s.settings(), &w.s));
    assert!(
        s.inner().records().iter().any(|r| r.eligible[2]
            && matches!(
                s.inner().timeline().rows()[r.timeline_index].state,
                EvaluationLabelState::Matured(_)
            )),
        "actual six-input C1 origins must mature despite repeated authority contention"
    );
    assert_eq!(d.native_at, Some(world::START + 880 * 5_000_000 + 2));
    assert!(s.requested_bytes().unwrap() <= 16 * 1024 * 1024);
    assert!(s.qualification().is_none());
}
#[test]
fn native_reference_acceptance_busy_read_cannot_mature_before_a_real_loss_is_rechecked() {
    let mut w = world::World::new();
    let cache = Mutex::new(LaneCache::default());
    let models = ModelRegistry::new();
    let mut d = SampledStudyDriver::new(w.s.clone(), world::START);
    let at = w.tick(0, true);
    d.poll(&cache, &authority(&w, at), &w.reader, &models, || {
        at + 500_000
    })
    .unwrap();
    let deadline = world::START + 600_500_000;
    for i in 1..=120 {
        let at = w.tick(i, true);
        d.poll(&cache, &authority(&w, at), &w.reader, &models, || at + 1)
            .unwrap();
    }
    let at = world::START + 600_000_000;
    assert!(
        d.study.as_ref().unwrap().inner().timeline().rows()[0]
            .endpoint
            .is_some()
    );
    let revoke = w.reader.revoke();
    d.authority_busy(deadline + 1).unwrap();
    assert_eq!(
        d.study.as_ref().unwrap().inner().timeline().rows()[0].state,
        EvaluationLabelState::Pending,
        "an unread current authority must not advance or finalize the study"
    );
    drop(revoke);
    let _ = d.poll(&cache, &authority(&w, at), &w.reader, &models, || {
        deadline + 2
    });
    assert!(
        matches!(
            d.study.as_ref().unwrap().inner().timeline().rows()[0].state,
            EvaluationLabelState::Excluded(_)
        ),
        "persistent producer loss must clear the endpoint BEFORE overdue maturation"
    );
}
#[test]
fn native_reference_acceptance_cached_invalid_context_does_not_revoke_the_same_episode_twice() {
    let mut w = world::World::new();
    let cache = Mutex::new(LaneCache::default());
    let models = ModelRegistry::new();
    let mut d = SampledStudyDriver::new(w.s.clone(), world::START);
    let at = w.tick(0, true);
    d.poll(&cache, &authority(&w, at), &w.reader, &models, || at)
        .unwrap();
    w.market.validity = BookValidity::Stale;
    let bad = w.tick(1, true);
    for now in [bad + 1, world::START + 10_000_100] {
        let mut a = authority(&w, now);
        a.source.validity = BookValidity::Valid;
        a.source.received_at_us = now;
        d.poll(&cache, &a, &w.reader, &models, || now).unwrap();
    }
    w.market.validity = BookValidity::Valid;
    let good = w.tick(2, true);
    d.poll(&cache, &authority(&w, good), &w.reader, &models, || {
        good + 200
    })
    .unwrap();
    assert_eq!(
        d.native_at,
        Some(good + 200),
        "re-reading cached invalid Context must not move the floor past a valid recovery"
    );
    assert_eq!(d.study.as_ref().unwrap().observed, 2);
}
#[test]
fn native_reference_acceptance_duplicates_never_renew_a_price_or_acceptance_clock() {
    let mut w = world::World::new();
    let cache = Mutex::new(LaneCache::default());
    let models = ModelRegistry::new();
    let mut d = SampledStudyDriver::new(w.s.clone(), world::START);
    let at = w.tick(0, true);
    d.poll(&cache, &authority(&w, at), &w.reader, &models, || at + 37)
        .unwrap();
    d.authority_busy(at + 2_000_000).unwrap();
    let mut a = authority(&w, at + 5_000_037);
    a.source.received_at_us = a.assessed_at_us;
    d.poll(&cache, &a, &w.reader, &models, || a.assessed_at_us)
        .unwrap();
    assert_eq!(d.native_at, Some(at + 37));
    assert_eq!(d.study.as_ref().unwrap().observed, 1);
}
#[test]
fn native_reference_acceptance_unknown_authority_never_substitutes_a_foreign_settings_arc() {
    let mut w = world::World::new();
    let at = w.tick(0, true);
    let mut d = SampledStudyDriver::new(w.s.clone(), world::START);
    d.authority_busy(at + 1).unwrap();
    let mut a = authority(&w, at + 2);
    a.settings = world::settings();
    assert_eq!(a.settings.fingerprint(), w.s.fingerprint());
    assert!(!Arc::ptr_eq(&a.settings, &w.s));
    assert_eq!(
        d.poll(
            &Mutex::new(LaneCache::default()),
            &a,
            &w.reader,
            &ModelRegistry::new(),
            || at + 2
        )
        .unwrap_err(),
        InputReason::ForeignSettings
    );
    assert!(d.study.is_none());
}
#[test]
fn native_reference_acceptance_authority_lock_is_nonwaiting_and_keeps_absence_explicit() {
    use super::super::sampled_authority::read;
    let m = Mutex::new(Some(7));
    let held = m.lock().unwrap();
    let at = std::time::Instant::now();
    assert_eq!(read(&m, |v| *v), Ok(None));
    assert!(at.elapsed() < Duration::from_millis(10));
    drop(held);
    assert_eq!(read(&m, |v| *v), Ok(Some(7)));
    let m = Mutex::new(None::<u64>);
    assert_eq!(read(&m, |v| *v), Err("APPLIED_SETTINGS_UNAVAILABLE"));
}
#[test]
fn native_reference_acceptance_poisoned_authority_is_not_an_ordinary_busy_retry() {
    use super::super::sampled_authority::read;
    let m = Mutex::new(Some(7));
    let _ = std::panic::catch_unwind(|| {
        let _guard = m.lock().unwrap();
        panic!("injected authority poison");
    });
    assert_eq!(read(&m, |v| *v), Err("RUNTIME_AUTHORITY_POISONED"));
}
