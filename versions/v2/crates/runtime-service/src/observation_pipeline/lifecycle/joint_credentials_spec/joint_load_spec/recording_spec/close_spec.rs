//! Verify actual joined captures without restoring live authority or retaining a dataset.
use super::{fixture::Fixture, history::Expected, ownership, record_value};
use v2_market_dataset::{
    CompatibleDatasetSegment, SegmentManifest, read_compatible_segment, read_observation_family,
};
use v2_market_observation::{
    DataClass, LimitationCode, ObservationFamily as F, ObservationPayload as P,
};
use v2_runtime_core::ObservationPolicy;

pub(super) fn verify(f: Fixture, expected_history: &[Expected; 3]) {
    let expected_base: Vec<_> = f.kernel.expected.iter().map(record_value).collect();
    let settings = f.kernel.settings.clone();
    f.pipeline.observe_capture(false);
    assert!(f.pipeline.positioning_supervisor.stop_complete_for_test());
    assert!(f.pipeline.top_account_supervisor.stop_complete_for_test());
    assert!(f.pipeline.top_position_supervisor.stop_complete_for_test());
    assert_eq!(f.pipeline.reference_supervisor.stop().orphan_lanes, 0);
    assert_eq!(f.pipeline.rpi_supervisor.stop().orphan_workers, 0);
    assert_eq!((f.f1.starts(), f.f1.stops()), (1, 1));
    assert_eq!((f.f2.counters().0, f.f2.counters().1), (1, 1));
    assert_eq!((f.f3.counters().0, f.f3.counters().1), (1, 1));
    assert!(f.reference.closed() && f.rpi.closed());
    let mut disabled = settings.candidate().clone();
    disabled.observation_policy = ObservationPolicy::disabled();
    let stopped = f.port.apply(disabled).unwrap();
    ownership::until("recording owner retirement", || {
        f.pipeline.apply_settings(stopped.clone())
    });
    drop(f.pipeline);
    f.receipts.verify();
    ownership::until(
        "controlled history source completed and supervisor dropped",
        || f.history.exited() && f.history_owner.upgrade().is_none(),
    );
    assert_eq!(f.history.stats(), [3, 3, 3, 0]);
    drop(f.kernel);
    super::super::super::recording::wait_complete(&f.root, f.capture.as_str());
    let historical = read_observation_family(
        &f.root.join("companion"),
        &f.capture,
        settings.revision(),
        settings.fingerprint(),
        F::HistoricalOpenInterest,
    )
    .unwrap();
    assert!(historical.incomplete.is_none() && historical.losses.is_empty());
    assert_eq!(historical.lineage_overflow, 0);
    assert!(historical.historical_dispositions.is_empty());
    let facts: Vec<_> = historical
        .records
        .iter()
        .filter(|v| v.observation.header.data_class != DataClass::QualityMetadata)
        .collect();
    assert_eq!(facts.len(), 3);
    for (row, expected) in facts.iter().zip(expected_history) {
        let o = row.observation;
        assert_eq!(o.header.sample.event_time_us, expected.period_end);
        assert_eq!(o.header.sample.receive_time_us, expected.receive);
        assert!(o.header.limitations.contains(LimitationCode::DatasetOnly));
        let P::HistoricalOpenInterest {
            open_interest_compatibility_base,
            provider_reported_value,
            request_sequence,
            ..
        } = o.payload
        else {
            panic!("non-historical fact in historical capture")
        };
        assert_eq!(request_sequence, expected.sequence);
        assert_eq!(
            open_interest_compatibility_base,
            100.0 + expected.sequence as f64
        );
        assert_eq!(provider_reported_value, 20_000.0 + expected.sequence as f64);
        assert!(
            row.metrics.is_empty(),
            "history cannot persist online metrics"
        );
    }
    let run = f.root.join("base").join(f.capture.as_str());
    let mut actual_base = Vec::new();
    let mut evidence_rows = 0;
    for path in ownership::files(&run)
        .iter()
        .filter(|p| p.to_string_lossy().ends_with(".manifest.json"))
    {
        let manifest: SegmentManifest =
            serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
        assert!(
            manifest.complete
                && manifest.incomplete_reason.is_none()
                && manifest.loss_ranges.is_empty()
        );
        let CompatibleDatasetSegment::Current(rows) = read_compatible_segment(
            &run.join(manifest.parquet_file),
            manifest.schema_version,
            &manifest.feature_versions,
        )
        .unwrap() else {
            panic!("new fixture produced legacy base rows")
        };
        for row in rows {
            assert!(row.loss_stage.is_none() && row.loss_count == 0);
            if row.record_type == "normalized_market_event" {
                actual_base.push(record_value(&row));
            } else {
                assert_eq!(row.record_type, "evidence_snapshot");
                evidence_rows += 1;
            }
        }
    }
    assert_eq!(actual_base, expected_base);
    assert_eq!((actual_base.len(), evidence_rows), (8, 8));
    ownership::footprint(&f.root);
    println!(
        "JOINT_HISTORY_CLOSED base_inputs=8 base_evidence=8 historical_facts=3 native_source_owner_child_joined=true base_physical_complete=true legacy_workers=process_reap no_live_restore=true"
    );
}
