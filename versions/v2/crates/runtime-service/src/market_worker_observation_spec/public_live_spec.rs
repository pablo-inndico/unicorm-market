#![cfg(test)]
//! Explicit real-source characterization; not a synthetic load/performance gate.
use super::*;
use std::{path::PathBuf, sync::RwLock};
use v2_runtime_core::{BookDepth, ObservationPolicy, SharedSettingsSnapshot};

#[path = "public_live_spec/report.rs"]
mod report;
#[path = "public_live_spec/setup.rs"]
mod setup;

#[path = "public_live_spec/recovery_spec.rs"]
mod recovery;

#[test]
#[cfg(unix)]
#[ignore = "one330s real public runtime campaign; owned root and external network required"]
fn sustained_public_sources_reach_the_existing_runtime_publication() {
    assert!(!cfg!(debug_assertions), "release artifact required");
    let mut probe = setup::Probe::start();
    let startup = Instant::now() + Duration::from_secs(20);
    while !probe.observation.ordinary_ready_for_test(&probe.settings) {
        assert!(
            Instant::now() < startup,
            "INTERNAL owner activation deadline"
        );
        probe.turn();
    }
    let completion = probe.observation.active_completion();
    let epoch = Instant::now();
    let mut report = report::Report::default();
    let mut next = epoch;
    while epoch.elapsed() < Duration::from_secs(330) {
        probe.turn();
        if Instant::now() >= next {
            report.observe(&probe, epoch.elapsed().as_secs());
            next = Instant::now() + Duration::from_secs(1);
        }
    }
    // Retain the actual last publication/status before disable clears sources.
    report.finish(&probe, epoch.elapsed());
    let cleanup = Instant::now() + Duration::from_secs(20);
    probe.disable();
    probe.finish_disabled(|| completion.finished(), cleanup);
    let diagnostic = probe.observation.take_completion_diagnostic(&mut None);
    println!(
        "PUBLIC_CLEANUP owner_finished=true retired_depth=0 disposition={diagnostic:?} legacy_workers=process_reap"
    );
    assert!(
        !probe.root.join("base").exists() && !probe.root.join("companion").exists(),
        "INTERNAL recording-OFF created a dataset root"
    );
    println!(
        "PUBLIC_COMPLETE recording=false instrumentation_only=true task9_14_verdict=REQUIRES_ROUTE_ASSESSMENT"
    );
}

#[test]
#[cfg(unix)]
#[ignore = "local-only forced missed-maintenance cleanup proof; owned root, no network"]
fn disabled_cleanup_retries_a_forced_missed_plan_without_public_sources() {
    let mut probe = setup::Probe::start();
    probe.settings = {
        let mut state = probe.state.lock().unwrap();
        let mut candidate = state.staged.clone();
        candidate.observation_policy = ObservationPolicy::disabled();
        candidate.observation_policy.executed_trade_bridge = true;
        state.market_enabled = false;
        let settings = state.settings.apply(candidate.clone()).unwrap();
        state.staged = candidate;
        state.runtime.reconfigure_from_settings();
        settings
    };
    let startup = Instant::now() + Duration::from_secs(2);
    while !probe.observation.ordinary_ready_for_test(&probe.settings) {
        assert!(Instant::now() < startup, "local ordinary owner activation");
        probe.turn();
    }
    let completion = probe.observation.active_completion();
    let held = probe.observation.clone();
    // Deterministically refuse the first non-blocking disabled-plan commit.
    // No public adapter is started: every turn has market_enabled=false and
    // only the ordinary executed-trade owner is enabled, without any inputs.
    held.with_active_read_lock(|| probe.disable());
    assert!(
        !completion.finished(),
        "missed plan unexpectedly retired the owner"
    );
    assert!(probe.worker.retired_depth_adapters.is_empty());
    probe.finish_disabled(
        || completion.finished(),
        Instant::now() + Duration::from_secs(2),
    );
    assert!(!probe.root.join("base").exists() && !probe.root.join("companion").exists());
    println!(
        "PUBLIC_LOCAL_CLEANUP forced_missed_plan=true old_owner_finished=true retired_depth=0 public_adapters_started=0 recording=false"
    );
}

#[cfg(unix)]
#[path = "public_live_spec/stop_spec.rs"]
mod stop;
