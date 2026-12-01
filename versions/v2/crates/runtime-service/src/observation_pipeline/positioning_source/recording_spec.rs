//! Optional raw F1 recording through the actual owner; no external source I/O.
use super::{controller_fixture::FakeFactory, *};
use crate::evidence_pipeline_worker::capture_fixture::CaptureFixture;
use crate::observation_pipeline::ObservationPipeline;
use std::{
    path::{Path, PathBuf},
    sync::RwLock,
    time::{Duration, Instant},
};
use v2_market_dataset::{AsyncDatasetRecorder, BaseCaptureRunId, read_observation_family};
use v2_market_observation::{
    ObservationAvailability as A, ObservationFamily as F, ObservationPayload as P,
};
use v2_runtime_core::{DatasetPolicy, SettingsCandidate, SettingsPort};
struct Owned(PathBuf);
impl Owned {
    fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let root = std::env::temp_dir().join(format!(
            "v2-f1-record-{}-{}-{}",
            std::process::id(),
            crate::now_us(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir(&root).unwrap();
        Self(root)
    }
}
impl Drop for Owned {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
fn until(mut ready: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(2);
    while !ready() {
        assert!(
            Instant::now() < deadline,
            "owned recording fixture deadline"
        );
        std::thread::yield_now();
    }
}
fn footprint(root: &Path) -> (u64, usize) {
    let mut result = (0, 0);
    for entry in std::fs::read_dir(root).unwrap() {
        let entry = entry.unwrap();
        let meta = entry.metadata().unwrap();
        if meta.is_dir() {
            let child = footprint(&entry.path());
            result.0 += child.0;
            result.1 += child.1;
        } else {
            result.0 += meta.len();
            result.1 += 1;
        }
    }
    result
}
fn exercise(recording: bool) {
    let owned = Owned::new();
    let mut candidate = SettingsCandidate::minimal("BTCUSDT");
    candidate.dataset_policy = DatasetPolicy {
        enabled: recording,
        queue_capacity: 32,
        segment_rows: 8,
        retention_segments: 2,
    };
    candidate.observation_policy.global_account_ratio_sampler = true;
    candidate.observation_policy.companion_recording_enabled = recording;
    candidate.observation_policy.sampled_queue_capacity = 8;
    candidate.observation_policy.loss_lineage_capacity = 4;
    let settings = SettingsPort::new().apply(candidate).unwrap();
    let base = recording
        .then(|| AsyncDatasetRecorder::start(settings.clone(), owned.0.join("base")).unwrap());
    let base_status = base
        .as_ref()
        .map(|r| CaptureFixture::new(&settings, Arc::new(RwLock::new(r.status()))));
    let base_id = base
        .as_ref()
        .map(|r| BaseCaptureRunId::new(r.status().capture_run_id).unwrap());
    let factory = FakeFactory::default();
    let pipeline = ObservationPipeline::with_positioning_recording_root(
        owned.0.join("companion"),
        base_status.as_ref().map(CaptureFixture::link),
        Arc::new(factory.clone()),
    );
    let mut joined = None;
    let mut received = 0;
    let mut request = None;
    let mut expected_quality = None;
    let mut expected_fact = None;
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        until(|| {
            pipeline.apply_settings(settings.clone()) && pipeline.ordinary_ready_for_test(&settings)
        });
        joined = Some(pipeline.active_owner_joined_for_test());
        pipeline.observe_capture(true);
        until(|| pipeline.maintain_positioning(settings.clone()));
        until(|| factory.counters().0 == 1);
        if recording {
            until(|| {
                pipeline.cache.try_snapshot().is_some_and(|s| {
                    s.families
                        .iter()
                        .find(|f| f.family == F::GlobalAccountRatio)
                        .is_some_and(|f| f.telemetry.recorder_available)
                })
            });
        }
        received = crate::now_us();
        request = Some(factory.emit(received, 2.5).unwrap());
        until(|| {
            pipeline.cache.try_snapshot().is_some_and(|s| {
                s.global_account
                    .is_some_and(|g| g.availability == A::Authoritative && g.latest.is_some())
            })
        });
        let snapshot = pipeline.cache.try_snapshot().unwrap();
        let global = snapshot.global_account.unwrap();
        let value = global.latest.unwrap();
        let quality = global.quality.unwrap();
        assert_eq!(
            quality.details.kind,
            v2_market_observation::positioning::quality::GlobalAccountQualityKind::Healthy
        );
        expected_quality = Some(quality);
        expected_fact = Some(value);
        assert_eq!(value.details.long_short_ratio, 2.5);
        assert_eq!(
            (
                value.header.sample.source.settings_revision,
                value.header.sample.source.settings_fingerprint
            ),
            (settings.revision(), settings.fingerprint())
        );
        assert_eq!(value.header.sample.receive_time_us, received);
        assert_eq!(value.details.period_end_us, received - 10);
        assert!(Arc::ptr_eq(
            &factory
                .state
                .lock()
                .unwrap()
                .latest
                .as_ref()
                .unwrap()
                .settings,
            &settings
        ));
        if !recording {
            let family = snapshot
                .families
                .iter()
                .find(|f| f.family == F::GlobalAccountRatio)
                .unwrap();
            assert!(!family.telemetry.recorder_available);
            assert_eq!(family.telemetry.recorder_records, 0);
        }
        pipeline.observe_capture(false);
        until(|| factory.counters().1 == 1);
    }));
    pipeline.observe_capture(false);
    let stopped = pipeline.positioning_supervisor.stop();
    drop(pipeline);
    if let Some(joined) = joined {
        until(joined);
    }
    if let Some(base) = base.as_ref() {
        base.flush().unwrap();
    }
    drop(base);
    result.unwrap();
    assert!(stopped.complete, "source retirement: {stopped:?}");
    if recording {
        let capture = read_observation_family(
            &owned.0.join("companion"),
            base_id.as_ref().unwrap(),
            settings.revision(),
            settings.fingerprint(),
            F::GlobalAccountRatio,
        )
        .unwrap();
        assert_eq!(capture.base_capture_run_id, base_id);
        assert!(capture.incomplete.is_none());
        assert!(capture.losses.is_empty());
        assert_eq!(capture.lineage_overflow, 0);
        let mut facts = 0;
        let mut quality = 0;
        let mut original_quality_seen = false;
        let request = request.unwrap();
        for row in &capture.records {
            let header = row.observation.header;
            assert_eq!(
                (
                    header.sample.source.settings_revision,
                    header.sample.source.settings_fingerprint
                ),
                (settings.revision(), settings.fingerprint())
            );
            assert_eq!(
                header.sample.source.source_generation,
                request.sampler_generation
            );
            assert_eq!(header.sample.provider_sequence, 0);
            assert_eq!(row.metrics.len(), 1);
            let metric = &row.metrics[0];
            assert_eq!(
                metric.identity,
                v2_market_observation::MetricIdentity::new(
                    v2_market_observation::MetricId::GlobalAccountRatioChange,
                    v2_market_observation::FormulaId::RatioChangeV1,
                    v2_runtime_core::MeasurementUnit::Ratio,
                    v2_market_observation::positioning::GLOBAL_ACCOUNT_PERIOD_US,
                )
                .unwrap()
            );
            let context = row
                .global_account_change
                .as_ref()
                .expect("missing F1 G1 context");
            assert!(context.application_ordinal > 0);
            assert_eq!(metric.observed_at_us, context.admitted_at_us);
            assert!(context.admitted_at_us >= header.sample.receive_time_us);
            assert!(metric.value.is_none());
            assert_ne!(metric.availability, A::Authoritative);
            match row.observation.payload {
                P::GlobalAccountRatioDetails(v) => {
                    facts += 1;
                    let original = expected_fact.unwrap();
                    assert_eq!(header, original.header);
                    assert_eq!(v, original.details);
                    assert_eq!(v.request_sequence, request.request_sequence);
                    assert_eq!(
                        (
                            v.long_short_ratio,
                            v.long_account_fraction,
                            v.short_account_fraction
                        ),
                        (2.5, 0.6, 0.3)
                    );
                    assert_eq!(
                        (
                            v.request_started_us,
                            header.sample.receive_time_us,
                            v.period_end_us
                        ),
                        (received - 1, received, received - 10)
                    );
                }
                P::GlobalAccountQuality(q) => {
                    quality += 1;
                    let original = expected_quality.unwrap();
                    if q.assessment_sequence == original.details.assessment_sequence {
                        assert_eq!(header, original.header);
                        assert_eq!(q, original.details);
                        original_quality_seen = true;
                    }
                    assert_eq!(q.assessed_at_us, header.sample.receive_time_us);
                }
                _ => panic!("unexpected family payload"),
            }
        }
        assert_eq!(facts, 1);
        assert!(
            original_quality_seen,
            "original assessed Healthy quality missing or changed in raw roundtrip"
        );
        assert!(quality > 0, "quality rows must cross the actual recorder");
    } else {
        assert_eq!(
            std::fs::read_dir(&owned.0).unwrap().count(),
            0,
            "recording-OFF wrote market history"
        );
    }
    let (bytes, files) = footprint(&owned.0);
    assert!(
        bytes <= 2 * 1024 * 1024 && files <= 64,
        "fixture exceeded bound: {bytes}bytes/{files}files"
    );
}
#[test]
fn recording_disabled_actual_pipeline_publishes_one_fact_and_leaves_owned_root_empty() {
    exercise(false);
}
#[test]
fn optional_recording_roundtrips_raw_fact_quality_and_real_capture_link_after_join() {
    exercise(true);
}
