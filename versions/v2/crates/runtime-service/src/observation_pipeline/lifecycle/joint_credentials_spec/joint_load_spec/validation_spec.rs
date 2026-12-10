//! Exact counted receipts qualify the fixture without claiming full saturation acceptance.
use super::{drive::Counts, fixture::Fixture, ownership::until};
use crate::observation_pipeline::rpi_depth_status::RpiDepthStateCacheRead;
use std::sync::Arc;
use v2_market_observation::ObservationFamily as F;

pub(super) fn verify(f: &Fixture, c: &Counts) {
    let diagnostic_at = std::time::Instant::now() + std::time::Duration::from_secs(4);
    let mut diagnosed = false;
    until(
        "all ten source families consumed by actual typed owners",
        || {
            let Some(s) = f.pipeline.snapshot() else {
                return false;
            };
            let counts_match = [
                (F::ExecutedTrade, c.trades),
                (F::ReferencePrice, c.references),
                (F::ForcedLiquidation, c.liquidations),
                (F::CurrentOpenInterest, c.samples),
                (F::FundingPolicy, c.samples),
                (F::ProviderBasis, c.samples),
            ]
            .into_iter()
            .all(|(family, expected)| {
                s.families
                    .iter()
                    .any(|v| v.family == family && v.observed == expected)
            });
            let sampled = s
                .global_account
                .is_some_and(|v| v.reported_receipts == c.samples)
                && s.top_account
                    .as_ref()
                    .is_some_and(|v| v.raw.reported_receipts == c.samples)
                && s.top_position
                    .as_ref()
                    .is_some_and(|v| v.raw.reported_receipts == c.samples);
            let rpi = match f.pipeline.rpi_supervisor.try_snapshot() {
                RpiDepthStateCacheRead::Ready(Some(v)) => v
                    .book
                    .as_ref()
                    .is_some_and(|b| b.apply_ordinal == c.rpi - 1),
                _ => false,
            };
            let ready = counts_match && sampled && rpi;
            if !ready && !diagnosed && std::time::Instant::now() >= diagnostic_at {
                diagnosed = true;
                println!(
                    "JOINT_LOAD_FIXTURE_DRAIN public={counts_match} sampled={sampled} rpi={rpi}"
                );
                for v in s.families.iter() {
                    println!(
                        "JOINT_LOAD_FIXTURE_DRAIN_FAMILY {:?} observed={} telemetry={:?}",
                        v.family, v.observed, v.telemetry
                    );
                }
                println!(
                    "JOINT_LOAD_FIXTURE_SAMPLED f1={:?} f2={:?} f3={:?}",
                    s.global_account.map(|v| v.reported_receipts),
                    s.top_account.as_ref().map(|v| v.raw.reported_receipts),
                    s.top_position.as_ref().map(|v| v.raw.reported_receipts)
                );
            }
            ready
        },
    );
    let s = f.pipeline.snapshot().unwrap();
    for family in s.families.iter() {
        assert!(family.telemetry.queue_high_water <= family.telemetry.queue_capacity);
        assert!(family.telemetry.recorder_queue_capacity == 0);
        println!(
            "JOINT_LOAD_FIXTURE_FAMILY {:?} observed={} fair_turns={} queue_high_water={} queue_capacity={} queue_age_max_us={} body_max_us={}",
            family.family,
            family.observed,
            family.telemetry.fair_service_turns,
            family.telemetry.queue_high_water,
            family.telemetry.queue_capacity,
            family.telemetry.queue_age_max_us,
            family.telemetry.processing_latency_max_us
        );
    }
    let state = f.kernel.state.lock().unwrap();
    assert_eq!(state.runtime.canonical_revision(), c.canonical + 3);
    assert!(state.runtime.supervision().ticks > 3);
    assert!(Arc::ptr_eq(
        state.runtime.applied_settings_snapshot().unwrap(),
        &f.kernel.settings
    ));
    let market = state.runtime.market_snapshot();
    assert_eq!(
        (market.retained_bid_levels, market.retained_ask_levels),
        (1000, 1000)
    );
    drop(state);
    // Capacity-one presentation may legitimately drop the last load event.
    // Reoffer one identical immutable frame AFTER load; count these attempts
    // separately and never claim they were canonical inputs or load delivery.
    let final_frame = f
        .kernel
        .state
        .lock()
        .unwrap()
        .runtime
        .market_observation()
        .unwrap();
    let mut sync_attempts = 0;
    let current = |v: &v2_runtime_core::MarketVisualSnapshot| {
        v.source_timestamp_us == final_frame.source_timestamp_us
            && v.last_sequence == final_frame.market.last_update_id
            && v.book_validity == final_frame.market.validity
            && v.last_trade_price == final_frame.last_trade_price
            && v.mark_price == final_frame.mark_price
    };
    until(
        "actual evidence and passive projection finish their own admitted work",
        || {
            let evidence = f.kernel.evidence.status();
            if !current(&f.kernel.projection.snapshot()) {
                sync_attempts += 1;
                f.kernel.projection.try_publish(final_frame.clone());
            }
            evidence.queue.depth == 0
                && evidence.snapshot.generated_at_us > 0
                && current(&f.kernel.projection.snapshot())
        },
    );
    println!(
        "JOINT_LOAD_FIXTURE_POSTLOAD projection_sync_attempts={sync_attempts} projection_drops={}",
        f.kernel.projection.drops()
    );
    let (emitted, peak, refused) = f.rpi.counters();
    assert_eq!(emitted, c.rpi);
    assert_eq!(refused, 0);
    assert!(peak <= 8 * 1024 * 1024);
    assert!(!f.root.join("base").exists() && !f.root.join("companion").exists());
    println!(
        "JOINT_LOAD_FIXTURE_COUNTS trades={} references={} liquidations={} each_sampled={} rpi={} canonical={} no_history_claim=true no_acceptance_claim=true",
        c.trades, c.references, c.liquidations, c.samples, c.rpi, c.canonical
    );
}
