//! New regressions for operational cache failures, never an old approved-body replay.
use super::*;
use std::sync::RwLock;
fn s() -> v2_runtime_core::SharedSettingsSnapshot {
    v2_runtime_core::SettingsPort::new()
        .restore(&v2_runtime_core::FileSettingsRepository::new(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../audits/evidence/live-validation-pilot-2026-12-04/settings.snapshot"
        )))
        .unwrap()
        .unwrap()
}
fn a(settings: v2_runtime_core::SharedSettingsSnapshot) -> CurrentAuthority {
    let mut source =
        v2_runtime_core::MarketRuntime::from_settings(Some(settings.clone())).source_state();
    source.validity = v2_runtime_core::BookValidity::Valid;
    source.source_generation = 1;
    source.sequence = 1;
    source.received_at_us = 1_000_000;
    CurrentAuthority {
        settings,
        source,
        fence: None,
        enabled: true,
        assessed_at_us: 1_000_000,
    }
}
fn reader() -> NativeReader {
    NativeReader::new(Arc::new(RwLock::new(
        v2_runtime_core::EvidenceSnapshot::unavailable(),
    )))
}
#[test]
fn c1_repair_cache_absence_is_not_a_foreign_settings_replacement() {
    let a = a(s());
    assert!(matches!(
        capture_native(&Mutex::new(LaneCache::default()), &a, &reader(), || a
            .assessed_at_us),
        Err(InputReason::Capacity)
    ));
}
#[test]
fn c1_repair_cache_job_age_does_not_revoke_native_market_authority() {
    let a = a(s());
    let mut cache = LaneCache::default();
    cache.settings = Some(a.settings.clone());
    cache.running_since_us = Some(1);
    assert!(matches!(
        capture_native(&Mutex::new(cache), &a, &reader(), || a.assessed_at_us),
        Err(InputReason::Capacity)
    ));
}
#[test]
fn c1_repair_cache_genuinely_foreign_arc_is_refused_before_reading_the_clock() {
    let a = a(s());
    let mut cache = LaneCache::default();
    let foreign = s();
    assert_eq!(a.settings.fingerprint(), foreign.fingerprint());
    assert!(!Arc::ptr_eq(&a.settings, &foreign));
    cache.settings = Some(foreign);
    assert!(matches!(
        capture_native(&Mutex::new(cache), &a, &reader(), || panic!(
            "foreign ownership must fail before native read"
        )),
        Err(InputReason::ForeignSettings)
    ));
}
use crate::analysis_provider::NativeOwner;
use v2_runtime_core::*;
#[path = "repair_fixture_spec.rs"]
mod world;
#[test]
fn c1_repair_driver_delivers_c1_and_mature_rows_despite_normal_book_reseeds() {
    let mut w = world::World::new();
    let registry = Arc::new(ModelRegistry::new());
    let mut driver = ModelLearningDriver::new(registry.clone());
    let cache = Mutex::new(LaneCache::default());
    for i in 0..=800 {
        let at = w.tick(i, true);
        let authority = CurrentAuthority {
            settings: w.s.clone(),
            source: w.market.source_state(),
            fence: w.reader.stable_fence(),
            enabled: true,
            assessed_at_us: at,
        };
        let _ = driver.poll(&cache, &authority, &w.reader, || at);
    }
    let status = registry.status(&w.s).unwrap();
    assert!(
        status.recorded > 0,
        "the actual learning driver must receive six-field C1 origins"
    );
    assert!(
        status.mature > 0,
        "raw book reseeding must not continually reset sampled-price outcomes"
    );
}
#[test]
fn c1_repair_cursor_does_not_reobserve_or_refresh_an_unchanged_expired_sample() {
    let mut w = world::World::new();
    let at = w.tick(0, true);
    let r = w.reader.read(&w.s, at).unwrap();
    let mut cursor = crate::book_analysis::reference::ReferenceCursor::default();
    assert!(cursor.is_new(&r.input, &r.context).unwrap());
    let aged = w.reader.read(&w.s, at + 3_500_000).unwrap();
    assert!(!cursor.is_new(&aged.input, &aged.context).unwrap());
    assert_eq!(
        aged.input
            .context
            .as_ref()
            .unwrap()
            .source
            .as_ref()
            .unwrap()
            .received_at_us,
        at
    );
    let at = w.tick(1, true);
    let next = w.reader.read(&w.s, at).unwrap();
    assert!(cursor.is_new(&next.input, &next.context).unwrap());
}

#[test]
fn c1_repair_capture_refuses_loss_since_canonical_authority() {
    let mut w = world::World::new();
    let at = w.tick(0, true);
    let authority = CurrentAuthority {
        settings: w.s.clone(),
        source: w.market.source_state(),
        fence: w.reader.stable_fence(),
        enabled: true,
        assessed_at_us: at,
    };
    let revoked = w.reader.revoke();
    drop(revoked);
    w.tick(1, true);
    assert!(matches!(
        capture_native(
            &Mutex::new(LaneCache::default()),
            &authority,
            &w.reader,
            || at + 5_000_000
        ),
        Err(InputReason::OutOfOrder)
    ));
}
#[test]
fn c1_repair_composition_preserves_sampled_epoch_after_raw_book_reseed() {
    let mut w = world::World::new();
    let mut at = 0;
    for i in 0..=800 {
        at = w.tick(i, true);
    }
    let mut lane = crate::book_analysis::composition::CompositionLane::new(
        Arc::new(Mutex::new(LaneCache::default())),
        w.reader.clone(),
    );
    let called = std::cell::Cell::new(false);
    let accepted = std::cell::Cell::new(false);
    lane.tick_with(
        crate::book_analysis::lane::Capture::Input(BookInput {
            schema_version: 1,
            settings: w.s.clone(),
            market: Arc::new(w.market.clone()),
            route: "native-test".into(),
            revision: 800,
            published_at_us: at,
        }),
        at,
        |input, c| {
            called.set(true);
            let selected = admit_analysis_inputs(input, c).unwrap();
            accepted.set(select_baseline_features(selected, &FeatureSchema::c1(), c).is_ok());
            Err(InputReason::NotAdmitted)
        },
        || 1,
        || None,
    );
    assert!(called.get());
    assert!(
        accepted.get(),
        "ordinary consumer must preserve the sampled Context epoch"
    );
}

#[test]
fn c1_repair_adaptive_owner_clears_late_loss_and_rejects_preloss_replay() {
    let mut w = world::World::new();
    let mut at = 0;
    for i in 0..=650 {
        at = w.tick(i, true);
    }
    let mut rows = AdaptiveRows::new(w.s.clone()).unwrap();
    let r = w.reader.read(&w.s, at).unwrap();
    rows.observe(r.input, &r.context).unwrap();
    let deadline = rows.rows()[0].temporal.deadline_us;
    let mut at = 0;
    for i in 651..=769 {
        at = w.tick(i, true);
    }
    let r = w.reader.read(&w.s, at).unwrap();
    rows.observe(r.input.clone(), &r.context).unwrap();
    rows.suspend_reference(deadline + 1).unwrap();
    assert_eq!(
        rows.rows()[0].temporal.state,
        EvaluationLabelState::Excluded(EvaluationExclusion::MissingEndpoint)
    );
    let mut c = r.context;
    c.as_of_us = deadline + 2;
    assert_eq!(rows.observe(r.input, &c), Err(InputReason::Stale));
}
#[test]
fn c1_repair_driver_unstable_loss_cannot_advance_into_false_maturity() {
    let mut w = world::World::new();
    let mut at = 0;
    for i in 0..=650 {
        at = w.tick(i, true);
    }
    let registry = Arc::new(ModelRegistry::new());
    let mut driver = ModelLearningDriver::new(registry.clone());
    let cache = Mutex::new(LaneCache::default());
    let poll = |d: &mut ModelLearningDriver, w: &world::World, at| {
        d.poll(
            &cache,
            &CurrentAuthority {
                settings: w.s.clone(),
                source: w.market.source_state(),
                fence: w.reader.stable_fence(),
                enabled: true,
                assessed_at_us: at,
            },
            &w.reader,
            || at,
        )
    };
    poll(&mut driver, &w, at).unwrap();
    for i in 651..=769 {
        at = w.tick(i, true);
    }
    poll(&mut driver, &w, at).unwrap();
    let pending = registry.status(&w.s).unwrap();
    assert!(pending.recorded > 0);
    assert_eq!(pending.mature, 0);
    let revocation = w.reader.revoke();
    assert_eq!(w.reader.loss_epoch(), None);
    w.market.last_receive_time_us = world::START + 770 * 5_000_000 + 1;
    poll(&mut driver, &w, w.market.last_receive_time_us).unwrap();
    let result = registry.status(&w.s).unwrap();
    assert_eq!(result.mature, 0);
    assert!(result.excluded > 0);
    drop(revocation);
}
#[test]
fn c1_repair_held_native_guard_returns_without_waiting_or_advancing_source_clocks() {
    let mut w = world::World::new();
    let at = w.tick(0, true);
    let authority = CurrentAuthority {
        settings: w.s.clone(),
        source: w.market.source_state(),
        fence: w.reader.stable_fence(),
        enabled: true,
        assessed_at_us: at,
    };
    let _held = w.native.write().unwrap();
    assert!(matches!(
        capture_native(
            &Mutex::new(LaneCache::default()),
            &authority,
            &w.reader,
            || at
        ),
        Err(InputReason::Capacity)
    ));
}
#[test]
fn c1_repair_explicit_invalid_slot_recovers_a_c1_origin_with_a_real_future_endpoint() {
    let mut w = world::World::new();
    let mut at = 0;
    for i in 0..=650 {
        at = w.tick(i, true);
    }
    let registry = Arc::new(ModelRegistry::new());
    let mut driver = ModelLearningDriver::new(registry.clone());
    let cache = Mutex::new(LaneCache::default());
    let poll = |d: &mut ModelLearningDriver, w: &world::World, now| {
        d.poll(
            &cache,
            &CurrentAuthority {
                settings: w.s.clone(),
                source: w.market.source_state(),
                fence: w.reader.stable_fence(),
                enabled: true,
                assessed_at_us: now,
            },
            &w.reader,
            || now,
        )
    };
    poll(&mut driver, &w, at).unwrap();
    assert_eq!(registry.status(&w.s).unwrap().recorded, 1);
    let epoch = w
        .reader
        .read(&w.s, at)
        .unwrap()
        .input
        .context
        .as_ref()
        .unwrap()
        .sampled
        .as_ref()
        .unwrap()
        .series_epoch;
    for i in 651..=770 {
        w.market.validity = if i == 670 {
            BookValidity::Unavailable
        } else {
            BookValidity::Valid
        };
        at = w.tick(i, true);
        let _ = poll(&mut driver, &w, at);
    }
    let r = w.reader.read(&w.s, at).unwrap();
    assert_eq!(
        r.input
            .context
            .as_ref()
            .unwrap()
            .sampled
            .as_ref()
            .unwrap()
            .series_epoch,
        epoch,
        "an explicitly observed invalid slot cannot reset retained native history"
    );
    let status = registry.status(&w.s).unwrap();
    assert!(
        status.mature > 0,
        "a new causal endpoint must recover the frozen C1 origin"
    );
}
