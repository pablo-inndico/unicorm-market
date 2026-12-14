#![cfg(test)]
use super::*;

#[derive(Default)]
pub(super) struct Report {
    cache_refreshes: u64,
    cache_delayed: u64,
    owner_snapshots: u64,
    first_saved: bool,
}

impl Report {
    pub(super) fn observe(&mut self, p: &setup::Probe, elapsed_s: u64) {
        let refreshed = crate::workers_observer::try_refresh_operator_snapshot(
            &p.state,
            &p.projection,
            &p.evidence,
            &p.published,
            &p.observation,
        );
        if refreshed {
            self.cache_refreshes += 1;
        } else {
            self.cache_delayed += 1;
        }
        let state = p.state.lock().unwrap();
        let market = state.runtime.market_snapshot();
        println!(
            "PUBLIC_TICK elapsed_s={elapsed_s} canonical_revision={} supervision_ticks={} normal={:?} futures={:?} spot={:?} current_oi={:?}",
            state.runtime.canonical_revision(),
            state.runtime.supervision().ticks,
            state.market_status.as_ref().map(|s| (
                &s.state,
                s.received_events,
                s.drops,
                s.parse_errors,
                s.source_generation
            )),
            state.futures_market_status.as_ref().map(|s| (
                &s.state,
                s.received_events,
                s.drops,
                s.parse_errors,
                s.source_generation
            )),
            state.spot_status.as_ref().map(|s| (
                &s.state,
                s.received_events,
                s.drops,
                s.parse_errors,
                s.source_generation
            )),
            state.open_interest_status
        );
        println!(
            "PUBLIC_NORMAL elapsed_s={elapsed_s} symbol={} validity={:?} generation={} first={} last={} previous={:?} exchange_us={} receive_us={} retained_bids={} retained_asks={} display={} limit={} coverage_bps={}/{} checksum={} gaps={} updates={} deep_refresh={} reason={:?}",
            market.symbol,
            market.validity,
            market.source_generation,
            market.first_update_id,
            market.last_update_id,
            market.previous_final_update_id,
            market.last_exchange_time_us,
            market.last_receive_time_us,
            market.retained_bid_levels,
            market.retained_ask_levels,
            market.requested_view_levels,
            market.canonical_depth_limit,
            market.bid_view_coverage_bps,
            market.ask_view_coverage_bps,
            market.checksum,
            market.gap_count,
            market.update_count,
            market.deep_refresh_required,
            market.loss_reason
        );
        drop(state);
        if let Some(snapshot) = p.observation.snapshot() {
            self.owner_snapshots += 1;
            assert_eq!(
                (snapshot.settings_revision, snapshot.settings_fingerprint),
                (p.settings.revision(), p.settings.fingerprint()),
                "INTERNAL owner Settings mismatch"
            );
            println!(
                "PUBLIC_FAMILIES elapsed_s={elapsed_s} published_us={} families={:?} metrics={:?}",
                snapshot.published_at_us, snapshot.families, snapshot.metrics
            );
            if refreshed && !self.first_saved {
                self.witness(p, "FIRST");
                self.first_saved = true;
            }
        }
    }

    fn witness(&self, p: &setup::Probe, label: &str) {
        let core = p.published.read().unwrap();
        assert_eq!(
            (core.applied_revision, core.applied_fingerprint),
            (Some(p.settings.revision()), Some(p.settings.fingerprint())),
            "INTERNAL composite Settings mismatch"
        );
        let wire = v2_runtime_core::encode_operator_snapshot(&core);
        assert!(wire.len() <= 262_144, "PROBE wire witness size limit");
        println!("PUBLIC_{label}_WIRE={wire}");
        if let Some(snapshot) = p.observation.snapshot() {
            let witness = format!("{snapshot:?}");
            assert!(witness.len() <= 131_072, "PROBE owner witness size limit");
            println!("PUBLIC_{label}_OWNER independent_owner_read=true value={witness}");
        }
        let state = p.state.lock().unwrap();
        println!(
            "PUBLIC_{label}_TRANSPORT normal={:?} futures={:?} spot={:?} current_oi={:?}",
            state.market_status,
            state.futures_market_status,
            state.spot_status,
            state.open_interest_status
        );
    }

    pub(super) fn finish(&self, p: &setup::Probe, elapsed: Duration) {
        self.witness(p, "LAST");
        println!(
            "PUBLIC_COUNTS observed_seconds={} cache_refresh_success={} cache_refresh_delayed={} owner_snapshot_reads={} raw_frame_count=UNAVAILABLE derived_emission_count=UNAVAILABLE counter_scope=observer_reads_not_domain_emissions",
            elapsed.as_secs_f64(),
            self.cache_refreshes,
            self.cache_delayed,
            self.owner_snapshots
        );
        println!(
            "PUBLIC_DISPOSITION healthy_zero_events_is_not_zero_volume=true history_numeric_online=false top_account=DISABLED_NO_CREDENTIAL top_position=DISABLED_NO_CREDENTIAL endpoint_health_requires_route_evidence=true"
        );
    }
}
