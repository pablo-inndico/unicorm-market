//! Actual lifecycle fixture; every failure is reported after owned cleanup.
use super::ownership::{Owned, footprint, remember, step, until, verify_closed};
use super::*;
use crate::evidence_pipeline_worker::capture_fixture::CaptureFixture;
use crate::observation_pipeline::ObservationPipeline;
use std::sync::RwLock;
use v2_market_dataset::{
    AsyncDatasetRecorder, BaseCaptureRunId, ObservationFamilyCapture, read_observation_family,
};
use v2_runtime_core::{DatasetPolicy, SettingsCandidate, SettingsPort};
pub(super) struct Proof {
    pub settings: SharedSettingsSnapshot,
    pub snapshot: Arc<v2_market_observation::ObservationSnapshot>,
    pub capture: Option<ObservationFamilyCapture>,
    pub requests: [Option<Request>; 2],
    pub ends: [u64; 2],
    pub received: [u64; 2],
    pub facts: [Option<v2_market_observation::positioning::snapshot::GlobalAccountFact>; 2],
    pub factory_counts: (u64, u64, u64),
    pub off_quality: Option<v2_market_observation::positioning::snapshot::GlobalAccountQualityFact>,
}
fn modern_settings(recording: bool) -> SharedSettingsSnapshot {
    let mut c = SettingsCandidate::minimal("BTCUSDT");
    c.dataset_policy = DatasetPolicy {
        enabled: recording,
        queue_capacity: 32,
        segment_rows: 8,
        retention_segments: 2,
    };
    c.observation_policy.global_account_ratio_sampler = true;
    c.observation_policy.companion_recording_enabled = recording;
    c.observation_policy.sampled_queue_capacity = 8;
    c.observation_policy.loss_lineage_capacity = 4;
    SettingsPort::new().apply(c).unwrap()
}
pub(super) fn exercise(recording: bool) -> Proof {
    run(recording, false)
}
pub(super) fn exercise_legacy() -> Proof {
    run(true, true)
}
fn run(recording: bool, legacy: bool) -> Proof {
    let mut owned = Owned::new();
    let factory = FakeFactory::default();
    let mut settings = None;
    let mut base = None;
    let mut base_id = None;
    let mut pipeline = None;
    let mut capture = None;
    let mut receipts = Vec::new();
    let mut saved = None;
    let mut requests = [None, None];
    let mut ends = [0, 0];
    let mut received = [0, 0];
    let mut facts = [None, None];
    let mut off_quality = None;
    let mut native_attempt = false;
    let constructing = std::cell::Cell::new(false);
    let attempt_pending = std::cell::Cell::new(false);
    let coverage_complete = std::cell::Cell::new(true);
    let phase = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let s = if legacy {
            super::legacy_fixture::load(&owned.root)
        } else {
            modern_settings(recording)
        };
        settings = Some(s.clone());
        native_attempt = true;
        constructing.set(true);
        base = recording
            .then(|| AsyncDatasetRecorder::start(s.clone(), owned.root.join("base")).unwrap());
        capture = base
            .as_ref()
            .map(|r| CaptureFixture::new(&s, Arc::new(RwLock::new(r.status()))));
        base_id = base
            .as_ref()
            .map(|r| BaseCaptureRunId::new(r.status().capture_run_id).unwrap());
        pipeline = Some(ObservationPipeline::with_positioning_recording_root(
            owned.root.join("companion"),
            capture.as_ref().map(CaptureFixture::link),
            Arc::new(factory.clone()),
        ));
        constructing.set(false);
        let p = pipeline.as_ref().unwrap();
        until(|| {
            attempt_pending.set(true);
            let accepted = p.apply_settings(s.clone());
            coverage_complete.set(remember(p, &mut receipts) && coverage_complete.get());
            attempt_pending.set(false);
            accepted && p.ordinary_ready_for_test(&s)
        });
        if recording {
            until(|| {
                p.cache.try_snapshot().is_some_and(|s| {
                    s.families
                        .iter()
                        .find(|f| f.family == F::GlobalAccountRatio)
                        .is_some_and(|f| f.telemetry.recorder_available)
                })
            });
        }
        assert_eq!(
            factory.counters().0,
            0,
            "recorder must be ready before capture"
        );
        p.observe_capture(true);
        until(|| p.maintain_positioning(s.clone()));
        if legacy {
            until(|| {
                p.cache.try_snapshot().is_some_and(|s|s.global_account.is_some_and(|g|
                g.quality.is_some_and(|q|q.details.kind==v2_market_observation::positioning::quality::GlobalAccountQualityKind::PolicyUpgradeRequired)))
            });
            assert_eq!(factory.counters(), (0, 0, 0));
            let snapshot = p.cache.try_snapshot().unwrap();
            assert_eq!(snapshot.global_account.unwrap().quality.unwrap().details.kind,
                v2_market_observation::positioning::quality::GlobalAccountQualityKind::PolicyUpgradeRequired);
            saved = Some(snapshot);
        } else {
            until(|| factory.counters().0 == 1);
            received[0] = crate::now_us();
            ends[1] = received[0] - 50;
            ends[0] = ends[1] - GLOBAL_ACCOUNT_PERIOD_US;
            requests[0] = Some(factory.emit_period(received[0], ends[0], 1.0).unwrap());
            until(|| {
                p.cache.try_snapshot().is_some_and(|s| {
                    s.global_account.is_some_and(|g| {
                        g.latest.is_some_and(|f| f.details.long_short_ratio == 1.0)
                    })
                })
            });
            facts[0] = p
                .cache
                .try_snapshot()
                .unwrap()
                .global_account
                .unwrap()
                .latest;
            received[1] = crate::now_us();
            requests[1] = Some(factory.emit_period(received[1], ends[1], 4.0).unwrap());
            until(|| {
                p.cache.try_snapshot().is_some_and(|s| {
                    s.global_account_change
                        .is_some_and(|g| g.series.value == Some(3.0))
                })
            });
            let snapshot = p.cache.try_snapshot().unwrap();
            facts[1] = snapshot.global_account.unwrap().latest;
            let change = snapshot.global_account_change.unwrap();
            assert_eq!(change.availability, A::Authoritative);
            assert_eq!(
                change.series.value.map(f64::to_bits),
                Some(3.0f64.to_bits())
            );
            assert_eq!(change.series.distinct_periods, 2);
            assert!(Arc::ptr_eq(
                &factory
                    .state
                    .lock()
                    .unwrap()
                    .latest
                    .as_ref()
                    .unwrap()
                    .settings,
                &s
            ));
            saved = Some(snapshot);
        }
        p.observe_capture(false);
        if legacy {
            let on = saved
                .as_ref()
                .unwrap()
                .global_account
                .unwrap()
                .quality
                .unwrap();
            let key =
                |q: v2_market_observation::positioning::snapshot::GlobalAccountQualityFact| {
                    (
                        q.header.sample.source.source_generation,
                        q.details.assessment_sequence,
                    )
                };
            until(|| {
                p.cache.try_snapshot().is_some_and(|s| {
                    s.global_account.is_some_and(|g| {
                        g.quality
                            .is_some_and(|q| q.details.kind == on.details.kind && key(q) > key(on))
                    })
                })
            });
            off_quality = p
                .cache
                .try_snapshot()
                .unwrap()
                .global_account
                .unwrap()
                .quality;
        } else {
            until(|| factory.counters().1 == 1);
        }
    }));
    let mut errors = Vec::new();
    let mut closed = !constructing.get() && !attempt_pending.get() && coverage_complete.get();
    if let Some(p) = pipeline.take() {
        closed &= remember(&p, &mut receipts);
        closed &= step(&mut errors, "source retirement", || {
            p.observe_capture(false);
            assert!(p.positioning_supervisor.stop().complete);
        })
        .is_some();
        closed &= step(&mut errors, "pipeline drop", || drop(p)).is_some();
    }
    if native_attempt {
        closed &= step(&mut errors, "owner/child completion", || {
            verify_closed(&receipts)
        })
        .is_some();
    }
    if let Some(b) = base.as_ref() {
        let _ = step(&mut errors, "base flush", || b.flush().unwrap());
    }
    closed &= step(&mut errors, "base writer join", || drop(base.take())).is_some();
    let capture_allowed = phase.is_ok() && errors.is_empty();
    let capture = if closed {
        owned.confirm_closed();
        let data = step(&mut errors, "post-close verification", || {
            let (bytes, files) = footprint(&owned.root);
            println!("fixture_bytes={bytes} fixture_files={files}");
            assert!(
                bytes <= 2 * 1024 * 1024 && files <= 64,
                "fixture resource bound"
            );
            if !capture_allowed {
                return None;
            }
            if legacy {
                super::legacy_fixture::check(&owned.root);
            }
            if recording {
                let s = settings.as_ref().unwrap();
                let capture = read_observation_family(
                    &owned.root.join("companion"),
                    base_id.as_ref().unwrap(),
                    s.revision(),
                    s.fingerprint(),
                    F::GlobalAccountRatio,
                )
                .unwrap();
                assert_eq!(capture.base_capture_run_id, base_id);
                Some(capture)
            } else {
                assert_eq!(
                    std::fs::read_dir(&owned.root).unwrap().count(),
                    0,
                    "recording OFF wrote history"
                );
                None
            }
        });
        let _ = step(&mut errors, "explicit root removal", || owned.remove());
        data.flatten()
    } else {
        eprintln!("quarantined native root: {}", owned.root.display());
        None
    };
    assert!(
        closed && errors.is_empty(),
        "fixture teardown: {errors:?}; closed={closed}"
    );
    phase.unwrap();
    Proof {
        settings: settings.unwrap(),
        snapshot: saved.unwrap(),
        capture,
        requests,
        ends,
        received,
        facts,
        factory_counts: factory.counters(),
        off_quality,
    }
}
