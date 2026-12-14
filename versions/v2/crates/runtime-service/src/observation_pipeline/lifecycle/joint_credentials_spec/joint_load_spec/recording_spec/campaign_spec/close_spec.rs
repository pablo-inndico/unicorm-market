//! Actual joins precede final scalar accounting and bounded retained-segment readback.
use super::{Fixture, ownership, pump::Counts};
use crate::observation_pipeline::linked_recorder::blocked_spec::Control;
use std::sync::Arc;
#[path = "depth_gap_context.rs"]
mod gap_context;
use v2_market_dataset::{RpiDepthRecord, read_observation_family, read_rpi_depth_capture};
use v2_market_observation::{ObservationFamily as F, ObservationSnapshot, RpiDepthObservation};
use v2_runtime_core::ObservationPolicy;
pub(super) fn finish(
    f: Fixture,
    gate: &Control,
    c: &Counts,
    _snapshot: Arc<ObservationSnapshot>,
) -> Vec<String> {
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
    ownership::until("actual recording owner retirement", || {
        f.pipeline.apply_settings(stopped.clone())
    });
    drop(f.pipeline);
    f.receipts.verify();
    ownership::until("history source actual termination", || {
        f.history.exited() && f.history_owner.upgrade().is_none()
    });
    assert_eq!(f.history.stats(), [c.samples, c.samples, c.samples, 0]);
    let mut failures = super::all_owner::finish(c.expected());
    if c.sampled_late_ticks != 0 {
        failures.push(format!(
            "sampled producer missed {}50ms stress ticks; required0",
            c.sampled_late_ticks
        ));
    }
    println!(
        "JOINT_SAMPLED_CADENCE missed50ms={} required=0 deferred_failure={}",
        c.sampled_late_ticks,
        c.sampled_late_ticks != 0
    );
    let unbound = super::all_owner::capture_unbound();
    let (ok, final_status) = gate.final_status();
    assert!(ok, "native recorder close failed");
    let expected = c.expected();
    for row in final_status {
        println!("JOINT_RECORDER_FINAL {row:?}");
        if matches!(row.family, F::RpiDepth | F::DerivedMetric) {
            continue;
        }
        assert_eq!(row.depth, 0);
        assert!(row.complete && row.last_error.is_none());
        if row.family == F::ExecutedTrade {
            assert!(row.drops > 0);
        } else {
            assert_eq!(
                row.drops, 0,
                "unrelated family capture degraded: {:?}",
                row.family
            );
        }
        let i = usize::from(row.family.code() - 1);
        if let Some(error) = super::capture_coverage::ordinary_fact_capture_error(
            row.family,
            row.market_records,
            row.drops,
            unbound[i],
            expected[i],
        ) {
            println!("JOINT_CAPTURE_FAILURE {error}");
            failures.push(error);
        }
    }
    let marker = f
        .kernel
        .state
        .lock()
        .unwrap()
        .runtime
        .market_observation()
        .unwrap()
        .observed_at_us;
    drop(f.kernel);
    let run = f.root.join("base").join(f.capture.as_str());
    ownership::until(
        "physical base completion, independently of semantic completeness",
        || run.join("run.complete.json").is_file() && !run.join("run.active").exists(),
    );
    assert!(!run.join("run.abandoned.json").exists());
    let rpi = read_rpi_depth_capture(
        &f.root.join("companion"),
        &f.capture,
        settings.revision(),
        settings.fingerprint(),
    )
    .unwrap();
    assert!(rpi.losses.is_empty() && rpi.lineage_overflow == 0);
    let last = rpi
        .records
        .iter()
        .rev()
        .find_map(|row| match row {
            RpiDepthRecord::Observation(RpiDepthObservation::Delta(v)) => Some(v),
            _ => None,
        })
        .expect("retained final RPI delta");
    assert_eq!(last.apply_ordinal, c.rpi + 1);
    assert_eq!((last.bids.len(), last.asks.len()), (1000, 1000));
    println!(
        "JOINT_RPI_READBACK retained_records={} retention_truncated={} final_ordinal={} no_loss=true",
        rpi.records.len(),
        rpi.retention_truncated,
        last.apply_ordinal
    );
    drop(rpi);
    let trade = read_observation_family(
        &f.root.join("companion"),
        &f.capture,
        settings.revision(),
        settings.fingerprint(),
        F::ExecutedTrade,
    )
    .unwrap();
    assert!(trade.incomplete.is_none() && !trade.records.is_empty());
    println!(
        "JOINT_TRADE_READBACK retained_records={} loss_lineages={} lineage_overflow={}",
        trade.records.len(),
        trade.losses.len(),
        trade.lineage_overflow
    );
    drop(trade);
    for family in [
        F::GlobalAccountRatio,
        F::TopTraderAccountRatio,
        F::TopTraderPositionRatio,
        F::FundingPolicy,
        F::ProviderBasis,
        F::CurrentOpenInterest,
        F::HistoricalOpenInterest,
        F::ReferencePrice,
        F::ForcedLiquidation,
    ] {
        let replay = read_observation_family(
            &f.root.join("companion"),
            &f.capture,
            settings.revision(),
            settings.fingerprint(),
            family,
        )
        .unwrap();
        assert!(
            replay.incomplete.is_none() && replay.losses.is_empty(),
            "retained readback {family:?}"
        );
        assert!(!replay.records.is_empty());
    }
    verify_base(&f.root, &run, c, marker, &settings);
    failures
}
fn verify_base(
    root: &std::path::Path,
    run: &std::path::Path,
    c: &Counts,
    marker: u64,
    s: &v2_runtime_core::SharedSettingsSnapshot,
) {
    let (mut inputs, mut evidence, mut queue_drops, mut recorded_loss, mut overflow, mut partial) =
        (0, 0, 0u64, 0u64, 0u64, 0);
    let mut marker_persisted = false;
    let mut depth_losses = std::collections::BTreeSet::new();
    let mut gaps = Vec::new();
    let mut upstream = gap_context::StageTotals::default();
    for path in ownership::files(run)
        .iter()
        .filter(|p| p.to_string_lossy().ends_with(".manifest.json"))
    {
        let (m, rows, drops) = super::verify::segment(path, run);
        queue_drops += drops;
        partial += usize::from(!m.complete);
        for gap in m
            .loss_ranges
            .iter()
            .filter(|v| v.stage == "source-sequence")
        {
            let headers = gaps.len() < c.depth as usize + 4;
            gaps.push(gap_context::GapEvidence::capture(
                m.segment_id,
                gap,
                &rows,
                headers,
            ));
        }
        for r in rows {
            assert_eq!(
                (r.source_revision, r.source_fingerprint),
                (s.revision(), s.fingerprint())
            );
            match r.record_type.as_str() {
                "normalized_market_event" => {
                    inputs += 1;
                    marker_persisted |= r.event_family == "depth"
                        && r.sequence == 103 + c.depth
                        && r.receive_time_us == marker;
                }
                "evidence_snapshot" => evidence += 1,
                "loss_lineage" => {
                    upstream.observe(&r);
                    let stage = r.loss_stage.as_deref().unwrap();
                    match stage {
                        "recorder-handoff" => recorded_loss += r.loss_count,
                        "recorder-loss-lineage-overflow" => overflow += r.loss_count,
                        "evidence-handoff"
                        | "evidence-context-handoff"
                        | "evidence-loss-lineage-overflow" => {}
                        _ => panic!("unknown loss stage {stage}"),
                    }
                    if r.event_family == "depth" {
                        for sequence in r.sequence_first..=r.sequence {
                            depth_losses.insert((
                                r.source.clone(),
                                r.instrument.clone(),
                                r.source_generation,
                                sequence,
                            ));
                        }
                    }
                }
                _ => panic!("unexpected base row type {}", r.record_type),
            }
        }
    }
    for witness in gaps {
        witness.verify(
            &depth_losses,
            [queue_drops, recorded_loss, overflow],
            &upstream,
        );
    }
    assert!(depth_losses.len() <= c.depth as usize + 3);
    assert_eq!(
        queue_drops,
        recorded_loss + overflow,
        "whole-run recorder loss reconciliation"
    );
    println!(
        "JOINT_BASE_MARKER inputs={inputs} evidence={evidence} expected_sequence={} expected_receive_us={marker} marker_persisted={marker_persisted}",
        103 + c.depth
    );
    assert!(
        inputs > 0 && evidence > 0 && marker_persisted,
        "independent fresh persistence witness"
    );
    let integrity = v2_market_dataset::verify_capture_run(run);
    if partial == 0 {
        assert!(
            integrity.complete,
            "loss-free semantic replay failed: {integrity:?}"
        );
    } else {
        assert!(
            !integrity.complete,
            "partial capture acquired replay authority"
        );
    }
    println!(
        "JOINT_BASE_READBACK inputs={inputs} evidence={evidence} queue_drops={queue_drops} recorded_loss={recorded_loss} overflow={overflow} partial_segments={partial} semantic_replay={integrity:?}"
    );
    let files = ownership::files(root);
    let bytes: u64 = files.iter().map(|p| p.metadata().unwrap().len()).sum();
    assert!(
        bytes <= 512 * 1024 * 1024 && files.len() <= 10_000,
        "owned capture disk budget: {bytes}/{}",
        files.len()
    );
    std::fs::write(root.join("joint-load-proof.json"),serde_json::to_vec(&serde_json::json!({
        "capture":run.file_name().unwrap().to_str().unwrap(),"base_inputs":inputs,"base_evidence":evidence,
        "queue_drops":queue_drops,"recorded_loss":recorded_loss,"overflow":overflow,"partial_segments":partial,
        "semantic_complete":integrity.complete,"disk_bytes":bytes,"file_count":files.len(),"marker_persisted":marker_persisted,
        "companion_retention_segments":2,"base_segment_retention":false})).unwrap()).unwrap();
    println!(
        "JOINT_CLOSED native_sources_owners_children_joined=true base_physical_complete=true historical_rows={} disk_bytes={bytes} files={} legacy_workers=process_reap no_lossless_claim_for_partial=true",
        c.samples,
        files.len()
    );
}
