use super::*;
use crate::{
    BaseCaptureRunId, RpiDepthRecorder, RpiDepthRecorderAdmission, RpiDepthRecorderConfig,
};
use v2_runtime_core::{SettingsCandidate, SettingsPort};

fn settings() -> SharedSettingsSnapshot {
    SettingsPort::new()
        .apply(SettingsCandidate::minimal("BTCUSDT"))
        .unwrap()
}

#[test]
fn scope_requires_the_complete_settings_allocation_and_component_prefix() {
    let settings = settings();
    let probe = RpiDepthWriterProbe::new(PathBuf::from("/owned"), settings.clone());
    assert!(Arc::ptr_eq(probe.settings_snapshot(), &settings));
    assert!(probe.matches(Path::new("/owned/family/run"), &settings));
    assert!(!probe.matches(Path::new("/owned-other/family"), &settings));
    let foreign = self::settings();
    assert_eq!(foreign.fingerprint(), settings.fingerprint());
    assert!(!probe.matches(Path::new("/owned/family"), &foreign));
    assert!(probe.requested_allocation_bytes() >= std::mem::size_of::<RpiDepthWriterProbe>());
}

#[test]
fn zero_samples_and_inflight_work_are_not_observed_zero_latency() {
    let probe = RpiDepthWriterProbe::new(PathBuf::from("/owned"), settings());
    let before = probe.snapshot();
    assert!(before.provisional && !before.invalid);
    for (i, stage) in RpiDepthWriterStage::ALL.iter().enumerate() {
        assert_eq!(*stage as usize, i);
        assert_eq!(before.stages[i].max_us, None);
        assert_eq!(before.stages[i].inflight, Some(0));
    }
    let span = probe.span(RpiDepthWriterStage::DataSync);
    let active = probe.snapshot().stages[RpiDepthWriterStage::DataSync as usize];
    assert_eq!(
        (active.started, active.inflight, active.max_us),
        (1, Some(1), None)
    );
    span.succeed();
    let ended = probe.snapshot().stages[RpiDepthWriterStage::DataSync as usize];
    assert_eq!(
        (ended.succeeded, ended.failed, ended.inflight),
        (1, 0, Some(0))
    );
    assert!(ended.max_us.is_some());
}

#[test]
fn abandoned_operations_and_overflow_remain_explicit() {
    let probe = RpiDepthWriterProbe::new(PathBuf::from("/owned"), settings());
    drop(probe.span(RpiDepthWriterStage::DataWrite));
    let failed = probe.snapshot().stages[RpiDepthWriterStage::DataWrite as usize];
    assert_eq!(
        (failed.succeeded, failed.failed, failed.inflight),
        (0, 1, Some(0))
    );
    probe.rows[0].started.store(u64::MAX, Ordering::Release);
    drop(probe.span(RpiDepthWriterStage::Segment));
    assert!(probe.snapshot().invalid);
}

struct Root(PathBuf);
impl Drop for Root {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.0).unwrap();
    }
}

fn generation(settings: &SharedSettingsSnapshot, generation: u64) -> super::super::RpiDepthRecord {
    use v2_market_observation::{
        IdentityProvenance, MarketFamily, PairIdentity, SourceIdentity, SourceRoute, VenueId,
    };
    super::super::RpiDepthRecord::Generation(super::super::RpiDepthGenerationRecord {
        identity: SourceIdentity::new(
            VenueId::Binance,
            MarketFamily::UsdM,
            PairIdentity::new("BTCUSDT").unwrap(),
            SourceRoute::RpiDepth,
            IdentityProvenance::PayloadVerified,
            generation,
            settings.revision(),
            settings.fingerprint(),
        ),
        previous_generation: generation.checked_sub(1).filter(|v| *v > 0),
        transition_time_us: generation * 1000,
        reason: if generation == 1 {
            super::super::RpiDepthGenerationReason::Started
        } else {
            super::super::RpiDepthGenerationReason::Recovery
        },
        metadata: super::super::RpiDepthGenerationMetadata::Exact {
            grid: v2_runtime_core::InstrumentGrid::from_increments("0.10", "0.001").unwrap(),
            provenance: v2_market_observation::RpiDepthGridProvenance {
                endpoint: v2_market_observation::RpiDepthGridEndpoint::BinanceUsdMExchangeInfo,
                market_family: MarketFamily::UsdM,
                symbol: PairIdentity::new("BTCUSDT").unwrap(),
                price_filter: v2_market_observation::RpiDepthGridFilter::PriceFilterTickSize,
                quantity_filter: v2_market_observation::RpiDepthGridFilter::LotSizeStepSize,
                metadata_fetch_time_us: generation * 100,
                source_generation: generation,
            },
        },
    })
}

#[test]
fn native_flushes_and_retention_match_the_actual_physical_capture() {
    let root = Root(std::env::temp_dir().join(format!("v2-writer-probe-{}", std::process::id())));
    std::fs::create_dir(&root.0).unwrap();
    let settings = settings();
    let probe = RpiDepthWriterProbe::install(root.0.clone(), settings.clone()).unwrap();
    let base = BaseCaptureRunId::new("writer-probe-native".to_owned()).unwrap();
    let config = RpiDepthRecorderConfig {
        item_capacity: 8,
        byte_capacity: 16384,
        segment_max_bytes: 1024,
        retention_segments: 2,
        loss_lineage_capacity: 8,
    };
    let recorder =
        RpiDepthRecorder::start(root.0.clone(), settings.clone(), base.clone(), config).unwrap();
    let records: Vec<_> = (1..=3).map(|n| generation(&settings, n)).collect();
    for record in &records {
        assert_eq!(
            recorder.try_record(record.clone(), settings.clone()),
            RpiDepthRecorderAdmission::Accepted
        );
    }
    recorder.close().unwrap(); // Actual worker join precedes final profile/readback.
    let capture = super::super::read_rpi_depth_capture(
        &root.0,
        &base,
        settings.revision(),
        settings.fingerprint(),
    )
    .unwrap();
    assert_eq!(capture.records, records[1..]);
    assert_eq!(capture.segment_count, 2);
    assert!(
        capture.retention_truncated && capture.losses.is_empty() && capture.lineage_overflow == 0
    );
    let snapshot = probe.snapshot();
    println!(
        "RPI_WRITER_NATIVE physical_retained_rows=2 committed_segments=3 actual_join=true snapshot={snapshot:?}"
    );
    assert_eq!(
        snapshot.stages[RpiDepthWriterStage::Segment as usize].succeeded,
        3,
        "actual native flush stages must be observed"
    );
    assert_eq!(snapshot.attached_workers, 1);
    for stage in RpiDepthWriterStage::ALL {
        let row = snapshot.stages[stage as usize];
        let expected = if matches!(
            stage,
            RpiDepthWriterStage::Close
                | RpiDepthWriterStage::CompletionWrite
                | RpiDepthWriterStage::CompletionSync
                | RpiDepthWriterStage::CompletionPublish
        ) {
            1
        } else {
            3
        };
        assert_eq!(
            (row.started, row.succeeded, row.failed, row.inflight),
            (expected, expected, 0, Some(0)),
            "{stage:?}"
        );
    }
    assert!(!snapshot.invalid);
}
