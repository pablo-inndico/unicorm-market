//! ONE bounded combined new-lane proof; artificial clocks, no external source.
use super::lane::*;
use std::{
    sync::{Arc, Mutex},
    time::Instant,
};
use v2_analysis_contracts::BookInput;
use v2_runtime_core::*;
#[test]
fn combined_deep_book_latency_memory_and_blocked_bypass_progress() {
    let mut candidate = SettingsCandidate::minimal("BTCUSDT");
    candidate.book_analysis.enabled = true;
    candidate.book_analysis.band_edges_bps = vec![1., 2., 5., 10., 25., 50., 100., 250.];
    let port = SettingsPort::new();
    let settings = port.apply(candidate).unwrap();
    let mut canonical = SessionRuntime::new(port, 32);
    let mut book = LocalOrderBook::new("BTCUSDT", BookDepth::L5);
    let levels = |bid: bool| {
        (1..=1000)
            .map(|n| BookLevel {
                price: if bid {
                    10000. - f64::from(n)
                } else {
                    10000. + f64::from(n)
                },
                quantity: if [1, 2, 3, 6, 11, 26, 51, 101].contains(&n) {
                    1000.
                } else {
                    1.
                },
            })
            .collect()
    };
    book.apply_snapshot(1, levels(true), levels(false), 1000);
    let cache = Arc::new(Mutex::new(LaneCache::default()));
    let mut lane = BookLane::new(cache.clone());
    let mut input = BookInput {
        schema_version: 1,
        settings,
        market: Arc::new(book.snapshot()),
        route: "normal-combined-proof".into(),
        revision: 1,
        published_at_us: 1000,
    };
    let mut cohort = LatencyWindow::new(1400);
    let start = Instant::now();
    let mut high = 0;
    for k in 0..1400u64 {
        let now = 1000 + k * 100000;
        let m = Arc::make_mut(&mut input.market);
        m.last_update_id = k + 1;
        m.last_receive_time_us = now;
        m.last_exchange_time_us = now;
        m.update_count = k + 1;
        input.revision = k + 1;
        input.published_at_us = now;
        canonical.accept_market_event(k + 1, now, now).unwrap();
        canonical.supervise_open_positions_at(now);
        let began = Instant::now();
        lane.tick(Capture::Input(input.clone()), now);
        cohort.observe(began.elapsed().as_micros() as u64);
        high = high.max(cache.lock().unwrap().metrics.owned_bytes);
    }
    let distribution = cohort.distribution();
    let c = cache.lock().unwrap();
    eprintln!(
        "DIAGNOSTIC status={} deadlines={} metrics={:?} nonready={:?}",
        c.status,
        c.metrics.deadline_misses,
        c.metrics,
        c.snapshot.as_ref().map(|s| s
            .persistence
            .anchors
            .iter()
            .filter(|a| !a.ready)
            .map(|a| (
                a.side,
                a.price,
                a.temporal_coverage_bps,
                a.current_sampled_run_us
            ))
            .collect::<Vec<_>>())
    );
    assert_eq!(c.status, "ADVISORY");
    assert_eq!(c.snapshot.as_ref().unwrap().persistence.anchors.len(), 16);
    assert!(c
        .snapshot
        .as_ref()
        .unwrap()
        .persistence
        .anchors
        .iter()
        .all(|a| a.ready));
    assert!(
        distribution.p95_us.unwrap() < 5000 && distribution.p99_us.unwrap() < 10000,
        "{distribution:?}"
    );
    assert_eq!(c.metrics.deadline_misses, 0);
    assert!(high <= MEMORY_LIMIT);
    drop(c);
    let held = cache.lock().unwrap();
    for k in 1400..1450 {
        let now = 1000 + k * 100000;
        canonical.accept_market_event(k + 1, now, now).unwrap();
        canonical.supervise_open_positions_at(now);
        lane.tick(Capture::Input(input.clone()), 1000 + k * 100000);
    }
    assert_eq!(canonical.canonical_revision(), 1450);
    assert_eq!(canonical.supervision().ticks, 1450);
    drop(held);
    assert!(start.elapsed().as_secs() < 20);
    eprintln!("COMBINED samples=1400 p50={:?} p95={:?} p99={:?} max={:?} owned_high={} canonical=1450 wall_us={}",distribution.p50_us,distribution.p95_us,distribution.p99_us,distribution.max_us,high,start.elapsed().as_micros());
}
