use super::lane::*;
use std::{
    sync::{Arc, Mutex},
    time::Instant,
};
use v2_analysis_contracts::*;
use v2_runtime_core::*;
fn input(at: u64) -> BookInput {
    let mut c = SettingsCandidate::minimal("BTCUSDT");
    c.book_analysis.enabled = true;
    let s = SettingsPort::new().apply(c).unwrap();
    let mut book = LocalOrderBook::new("BTCUSDT", BookDepth::L5);
    let levels = |buy| {
        (1..=1000)
            .map(|n| BookLevel {
                price: if buy {
                    10000. - f64::from(n)
                } else {
                    10000. + f64::from(n)
                },
                quantity: 1.,
            })
            .collect()
    };
    book.apply_snapshot(1, levels(true), levels(false), at);
    BookInput {
        schema_version: 1,
        settings: s,
        market: Arc::new(book.snapshot()),
        route: "normal-fixture".into(),
        revision: 1,
        published_at_us: at,
    }
}
#[test]
fn lane_keeps_same_arc_and_does_not_wait_for_an_observer_lock() {
    let cache = Arc::new(Mutex::new(LaneCache::default()));
    let mut lane = BookLane::new(cache.clone());
    let i = input(1000);
    let held = cache.lock().unwrap();
    let start = Instant::now();
    lane.tick(Capture::Input(i.clone()), 1000);
    assert!(start.elapsed().as_millis() < 100);
    drop(held);
    lane.tick(Capture::Input(i.clone()), 101000);
    let cached = cache.lock().unwrap();
    assert!(Arc::ptr_eq(cached.settings.as_ref().unwrap(), &i.settings));
}
#[test]
fn panic_and_deadline_only_invalidate_the_analytical_lane() {
    let cache = Arc::new(Mutex::new(LaneCache::default()));
    let mut lane = BookLane::new(cache.clone());
    let i = input(1000);
    lane.tick_with(
        Capture::Input(i.clone()),
        1000,
        |_, _, _| panic!("injected analytical failure"),
        || 0,
    );
    assert_eq!(cache.lock().unwrap().status, "FAULT");
    lane.tick_with(
        Capture::Input(i),
        101000,
        |a, i, t| a.assess(i, t),
        || 20001,
    );
    let c = cache.lock().unwrap();
    assert_eq!(c.status, "DEADLINE");
    assert!(c.snapshot.is_none());
}

#[test]
fn source_settings_replacement_and_projection_use_one_actual_snapshot() {
    let cache = Arc::new(Mutex::new(LaneCache::default()));
    let mut lane = BookLane::new(cache.clone());
    let mut i = input(1000);
    lane.tick(Capture::Input(i.clone()), 1000);
    let mut candidate = i.settings.candidate().clone();
    candidate.book_analysis.concentration_min_share = 0.5;
    i.settings = SettingsPort::new().apply(candidate).unwrap();
    Arc::make_mut(&mut i.market).last_update_id = 2;
    Arc::make_mut(&mut i.market).last_receive_time_us = 101000;
    i.published_at_us = 101000;
    i.revision = 2;
    lane.tick(Capture::Input(i.clone()), 101000);
    let cached = cache.lock().unwrap();
    let snap = cached.snapshot.as_ref().unwrap();
    assert!(Arc::ptr_eq(&snap.identity.settings, &i.settings));
    let mut v = v2_analysis_contracts::operator_book::BookView::empty("ADVISORY", "fixture");
    v.assessed_at_us = 101000;
    super::projection::fill(&mut v, snap);
    assert_eq!(v.bands[0].bid_quote, snap.profile.bids[0].depth.value());
    let wire = v2_analysis_contracts::operator_book::encode_book_view(&v).unwrap();
    let decoded = v2_analysis_contracts::operator_book::decode_book_view(&wire).unwrap();
    assert_eq!(decoded, v);
    assert!(decoded.bands[0].bid_structure_reason.contains("gap"));
    assert_eq!(
        decoded.provenance.unwrap().calculated_at_us,
        snap.identity.assessed_at_us
    );
    assert!(snap
        .persistence
        .anchors
        .iter()
        .all(|a| a.current_sampled_run_us == 0));
}

#[test]
fn complete_settings_over_budget_is_refused_without_allocating_an_owner() {
    let cache = Arc::new(Mutex::new(LaneCache::default()));
    let mut lane = BookLane::new(cache.clone());
    let mut i = input(1000);
    let mut candidate = i.settings.candidate().clone();
    candidate
        .book_analysis
        .band_edges_bps
        .reserve_exact(1048576);
    i.settings = SettingsPort::new().apply(candidate).unwrap();
    lane.tick(Capture::Input(i), 1000);
    let c = cache.lock().unwrap();
    assert_eq!(c.status, "BUDGET");
    assert!(c.snapshot.is_none());
    assert!(c.settings.is_none());
}

#[test]
fn late_publication_is_discarded_without_erasing_known_causal_samples() {
    let cache = Arc::new(Mutex::new(LaneCache::default()));
    let mut lane = BookLane::new(cache.clone());
    let mut i = input(1000);
    let mut candidate = i.settings.candidate().clone();
    candidate.operation_horizon_us = 75000000;
    i.settings = SettingsPort::new().apply(candidate).unwrap();
    let mut book = LocalOrderBook::new("BTCUSDT", BookDepth::L5);
    book.apply_snapshot(
        1,
        vec![
            BookLevel {
                price: 9995.,
                quantity: 100.,
            },
            BookLevel {
                price: 9900.,
                quantity: 1.,
            },
        ],
        vec![
            BookLevel {
                price: 10005.,
                quantity: 100.,
            },
            BookLevel {
                price: 10100.,
                quantity: 1.,
            },
        ],
        1000,
    );
    i.market = Arc::new(book.snapshot());
    for k in 0..=151u64 {
        let now = 1000 + k * 100000;
        let m = Arc::make_mut(&mut i.market);
        m.last_update_id = k + 1;
        m.last_receive_time_us = now;
        m.last_exchange_time_us = now;
        i.published_at_us = now;
        i.revision = k + 1;
        lane.tick_with(
            Capture::Input(i.clone()),
            now,
            |a, i, t| a.assess(i, t),
            || if k == 151 { 20001 } else { 0 },
        );
    }
    assert_eq!(cache.lock().unwrap().status, "DEADLINE");
    assert!(cache.lock().unwrap().snapshot.is_none());
    lane.tick_with(
        Capture::Input(i.clone()),
        15201000,
        |a, i, t| a.assess(i, t),
        || 0,
    );
    assert!(
        cache.lock().unwrap().snapshot.is_none(),
        "the late revision cannot be republished as a duplicate"
    );
    let m = Arc::make_mut(&mut i.market);
    m.last_update_id += 1;
    m.last_receive_time_us = 15301000;
    m.last_exchange_time_us = 15301000;
    i.published_at_us = 15301000;
    i.revision += 1;
    lane.tick_with(Capture::Input(i), 15301000, |a, i, t| a.assess(i, t), || 0);
    let c = cache.lock().unwrap();
    assert!(
        c.snapshot
            .as_ref()
            .unwrap()
            .persistence
            .anchors
            .iter()
            .all(|a| a.ready),
        "a completed but late calculation does not imply unknown market data"
    );
}
#[test]
fn native_publication_port_lends_same_arc_and_rejects_wrong_authority() {
    let cache = Arc::new(Mutex::new(LaneCache::default()));
    let mut lane = BookLane::new(cache.clone());
    let input = input(1000);
    let context = BookReadContext {
        settings: input.settings.clone(),
        source: input.market.source_state(),
        route: input.route.clone(),
        as_of_us: 1000,
    };
    lane.tick(Capture::Input(input), 1000);
    let c = cache.lock().unwrap();
    let native = c.book(&context).unwrap();
    assert!(Arc::ptr_eq(&native, c.snapshot.as_ref().unwrap()));
    let mut wrong = context.clone();
    wrong.settings = Arc::new((*context.settings).clone());
    assert_eq!(c.book(&wrong).unwrap_err(), FeatureError::ForeignSettings);
}
#[test]
fn memory_limit_wins_over_a_simultaneous_deadline_and_drops_the_owner() {
    let cache = Arc::new(Mutex::new(LaneCache::default()));
    let mut lane = BookLane::new(cache.clone());
    let mut i = input(1000);
    let mut candidate = i.settings.candidate().clone();
    candidate
        .book_analysis
        .band_edges_bps
        .reserve_exact((MEMORY_LIMIT - 704 * 1024 - 50000) / 8);
    i.settings = SettingsPort::new().apply(candidate).unwrap();
    lane.tick_with(Capture::Input(i), 1000, |a, i, t| a.assess(i, t), || 20001);
    let c = cache.lock().unwrap();
    assert_eq!(c.status, "BUDGET");
    assert!(c.snapshot.is_none());
    assert!(c.settings.is_none());
}
#[test]
fn a_late_panic_cannot_preserve_partially_written_temporal_state() {
    let cache = Arc::new(Mutex::new(LaneCache::default()));
    let mut lane = BookLane::new(cache.clone());
    let mut i = input(1000);
    lane.tick_with(
        Capture::Input(i.clone()),
        1000,
        |a, i, t| {
            let _ = a.assess(i, t);
            panic!("injected panic after temporal mutation")
        },
        || 20001,
    );
    assert_eq!(cache.lock().unwrap().status, "DEADLINE");
    assert!(cache.lock().unwrap().snapshot.is_none());
    let m = Arc::make_mut(&mut i.market);
    m.last_update_id = 2;
    m.last_receive_time_us = 101000;
    i.published_at_us = 101000;
    i.revision = 2;
    lane.tick_with(Capture::Input(i), 101000, |a, i, t| a.assess(i, t), || 0);
    let c = cache.lock().unwrap();
    assert!(c
        .snapshot
        .as_ref()
        .unwrap()
        .persistence
        .anchors
        .iter()
        .all(|a| a.current_sampled_run_us == 0));
}
