//! One genuine public receipt; fixture quota does not characterize retry policy.
use super::*;
use super::{
    control::{CaptureAuthority, PositioningPlan},
    controller::Controller,
    factory::{BinanceGlobalFactory, GlobalSampler, GlobalSamplerFactory, StartFailure},
};
use crate::observation_pipeline::{
    family_state::initial_families,
    ingress::ObservationIngress,
    linked_recorder_supervisor::LinkedRecorderState,
    positioning_owner::PositioningOwner,
    status::{ObservationCache, ObservationSnapshotState, publish_snapshot},
};
use std::time::{Duration, Instant};
use v2_market_data_binance::positioning::GlobalAccountRequestAdmission as Admission;
use v2_market_observation::{
    ObservationAvailability as A, ObservationPayload as P,
    positioning::quality::GlobalAccountQualityKind as K,
};
use v2_runtime_core::{SettingsCandidate, SettingsPort};
#[path = "public_receipt_quota.rs"]
mod quota;
use quota::{OneFactory, settings};
#[test]
#[ignore = "one public Binance request; explicit current native/network admission"]
fn credential_free_global_account_receipt_preserves_identity_clocks_and_explicit_availability() {
    let settings = settings();
    let factory = Arc::new(OneFactory::default());
    let authority = Arc::new(CaptureAuthority::default());
    let (ingress, mut receiver) = ObservationIngress::bounded(settings.clone());
    let mut controller = Controller::new(factory.clone(), authority.clone());
    controller.update_target(PositioningPlan::new(
        settings.clone(),
        authority.observe(true),
        Some(ingress.clone()),
    ));
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let mut owner = PositioningOwner::new(&settings);
        let mut families = initial_families(&settings);
        let mut fact = None;
        let mut last_quality = None;
        let began = Instant::now();
        let mut done = false;
        while began.elapsed() < Duration::from_secs(10) && !done {
            controller.tick_with_clock(crate::now_us);
            while let Some(item) = receiver.try_next() {
                assert!(Arc::ptr_eq(&item.settings, &settings));
                let sample = item.observation.header.sample;
                assert_eq!(
                    (
                        sample.source.settings_revision,
                        sample.source.settings_fingerprint
                    ),
                    (settings.revision(), settings.fingerprint())
                );
                assert_eq!(sample.source.source_generation, 1);
                assert_eq!(sample.source.pair.as_str(), "BTCUSDT");
                match item.observation.payload {
                    P::GlobalAccountRatioDetails(v) => {
                        assert!(fact.is_none());
                        assert_eq!(
                            (v.request_sequence, v.period_us),
                            (1, GLOBAL_ACCOUNT_PERIOD_US)
                        );
                        assert!(
                            v.request_started_us <= sample.receive_time_us
                                && sample.receive_time_us <= crate::now_us()
                        );
                        assert_eq!(sample.event_time_us, v.period_end_us);
                        assert!(v.matches_header(&item.observation.header));
                        fact = Some(item.observation);
                    }
                    P::GlobalAccountQuality(q) => {
                        assert!(q.matches_header(&item.observation.header));
                        if let Some(t) = q.telemetry {
                            assert!(t.requests <= 1);
                        }
                        if !matches!(q.kind, K::Starting | K::Healthy) {
                            assert!(
                                matches!(
                                    q.kind,
                                    K::ProviderNotReported
                                        | K::Dns
                                        | K::Timeout
                                        | K::Transport
                                        | K::Protocol
                                        | K::RateLimited
                                        | K::Oversized
                                        | K::Parse
                                ),
                                "unexpected local failure is not external unavailability: {q:?}"
                            );
                            assert_eq!(q.request_sequence, Some(1));
                            if q.kind == K::ProviderNotReported {
                                let (start, received) =
                                    (q.request_started_us.unwrap(), q.received_at_us.unwrap());
                                assert!(start <= received && received <= q.assessed_at_us);
                                assert!(q.period_end_us.is_none());
                            } else {
                                assert_eq!(
                                    (q.request_started_us, q.received_at_us, q.period_end_us),
                                    (None, None, None)
                                );
                            }
                        }
                        last_quality = Some(q);
                    }
                    _ => panic!("unexpected public F1 payload"),
                }
                owner.apply(&item, crate::now_us(), &mut families).unwrap();
                done = last_quality.is_some_and(|q| match q.kind {
                    K::Starting => false,
                    K::Healthy => {
                        fact.is_some()
                            && owner.snapshot(crate::now_us()).unwrap().availability
                                == A::Authoritative
                    }
                    _ => true,
                });
            }
            if !done {
                std::thread::sleep(Duration::from_millis(10));
            }
        }
        assert!(
            done,
            "public receipt diagnostic deadline; no implicit retry"
        );
        assert_eq!(factory.bound.load(Ordering::Acquire), 1);
        let (raw, change) = owner.snapshot_pair(crate::now_us()).unwrap();
        let cache = ObservationCache::new();
        assert!(publish_snapshot(
            &cache,
            &ingress,
            None,
            LinkedRecorderState::RecordingDisabled,
            &settings,
            ObservationSnapshotState {
                public_trades: None,
                reference_point_witness: None,
                oi_point_witness: None,
                reference_witness: None,
                rpi_fact: None,
                top_account: None,
                top_position: None,
                families: &families,
                metrics: &[],
                reference: None,
                open_interest: None,
                liquidation: None,
                global_account: Some(raw),
                global_account_change: Some(change)
            }
        ));
        let snapshot = cache.try_snapshot().unwrap();
        let raw = snapshot.global_account.unwrap();
        let change = snapshot.global_account_change.unwrap();
        assert_eq!(
            (snapshot.settings_revision, snapshot.settings_fingerprint),
            (settings.revision(), settings.fingerprint())
        );
        assert_eq!(raw.reported_receipts, u64::from(fact.is_some()));
        if let Some(fact) = fact {
            assert_eq!(raw.latest.unwrap().header, fact.header);
            let P::GlobalAccountRatioDetails(v) = fact.payload else {
                unreachable!()
            };
            assert_eq!(raw.latest.unwrap().details, v);
            assert_eq!(raw.availability, A::Authoritative);
            assert_eq!(change.availability, A::Warming);
            assert!(change.series.value.is_none());
            println!(
                "F1_PUBLIC_REPORTED=endpoint=https://fapi.binance.com/futures/data/globalLongShortAccountRatio;period=5m;limit=1;requests=1;fact={fact:?}"
            );
        } else {
            assert!(raw.latest.is_none());
            assert_eq!(raw.availability, A::Unavailable);
            assert!(change.series.value.is_none());
            println!(
                "F1_PUBLIC_UNAVAILABLE=quality={last_quality:?};requests_bound=1;no_fabricated_fact=true;successful_collection=false"
            );
        }
        println!(
            "F1_PUBLIC_SNAPSHOT=raw={raw:?};change={change:?};recording=false;quota_guard_is_fixture_only=true"
        );
    }));
    let stop = controller.stop();
    drop(controller);
    assert!(
        stop.complete && stop.unknown_incidents == 0 && !stop.shutdown_failed,
        "actual public source retirement: {stop:?}"
    );
    result.unwrap();
    println!("F1_PUBLIC_CLEANUP={stop:?};source_handles_disposed=true");
}
