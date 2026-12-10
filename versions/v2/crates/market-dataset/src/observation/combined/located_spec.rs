use super::*;
use crate::observation::rpi_depth::{
    RpiDepthGenerationMetadata, RpiDepthGenerationReason, RpiDepthGenerationRecord, RpiDepthRecord,
    replay_rpi_depth_records, replay_rpi_depth_records_located,
};

#[test]
fn executed_origin_retains_physical_index_across_application_sorting() {
    let (settings, mut data) = fixture(2);
    data.records[1].metrics[0].value = Some(777.0);
    data.records.swap(0, 1);
    let result = reconstruct_located(&data, &settings);
    assert!(matches!(result.outcome, O::Diverged(_)));
    assert_eq!(
        result.record_index,
        Some(0),
        "original capture index, not ordinal rank"
    );
    assert_eq!(
        result.outcome,
        reconstruct(&data, &settings),
        "legacy diagnostic preserved"
    );
}

fn generations() -> Vec<RpiDepthRecord> {
    let (_, data) = fixture(1);
    let mut identity = data.records[0].observation.header.sample.source;
    identity.route = SourceRoute::RpiDepth;
    vec![
        RpiDepthRecord::Generation(RpiDepthGenerationRecord {
            identity,
            previous_generation: None,
            transition_time_us: 90,
            reason: RpiDepthGenerationReason::Started,
            metadata: RpiDepthGenerationMetadata::LegacyUnavailable,
        });
        2
    ]
}

#[test]
fn native_origin_is_attached_in_the_actual_replay_loop_without_parsing_errors() {
    let rows = generations();
    let result = replay_rpi_depth_records_located(&rows, 1_000).unwrap_err();
    assert_eq!(result.record_index, Some(1));
    assert_eq!(
        result.error,
        replay_rpi_depth_records(&rows, 1_000).unwrap_err()
    );
}

#[test]
fn invalid_native_capacity_is_structural_and_receives_no_invented_row() {
    let rows = generations();
    let result = replay_rpi_depth_records_located(&rows, 0).unwrap_err();
    assert_eq!(result.record_index, None);
    assert_eq!(
        result.error,
        replay_rpi_depth_records(&rows, 0).unwrap_err()
    );
}

fn inputs(data: ObservationFamilyCapture) -> crate::observation::combined::input::Inputs {
    use crate::observation::{BaseCaptureRunId, rpi_depth::RpiDepthCapture};
    let id = BaseCaptureRunId::new("located-proof").unwrap();
    crate::observation::combined::input::Inputs {
        base_disposition: crate::combined::BaseReplayDisposition::VerifiedSchema3,
        id: id.clone(),
        items: vec![],
        oi_recorded_order: vec![],
        captures: ObservationFamily::ALL
            .into_iter()
            .map(|family| {
                let capture = if family == ObservationFamily::ExecutedTrade {
                    data.clone()
                } else {
                    ObservationFamilyCapture::default()
                };
                (family, capture)
            })
            .collect(),
        rpi_capture: RpiDepthCapture {
            base_capture_run_id: id,
            records: generations(),
            losses: vec![],
            lineage_overflow: 0,
            segment_count: 0,
            retention_truncated: false,
        },
    }
}

#[test]
fn actual_engine_origins_compose_and_unknown_family_keeps_known_candidates() {
    use crate::combined::{
        SemanticDivergenceOrder as Order, SemanticReplayLocation as Location,
        SemanticReplayStage as Stage,
    };
    use crate::observation::combined::{origins::DiagnosticsBuilder, rpi};
    let (settings, mut data) = fixture(2);
    data.records[1].metrics[0].value = Some(777.0);
    data.records.swap(0, 1);
    let original = data.clone();
    let inputs = inputs(data);
    let executed = reconstruct_located(inputs.capture(ObservationFamily::ExecutedTrade), &settings);
    let native = rpi::reconstruct(&inputs.rpi_capture);
    let mut builder = DiagnosticsBuilder::new(&inputs);
    builder.report(
        Stage::RpiDepth,
        &native.outcome,
        native
            .record_index
            .map(|record_index| Location::RpiRecord { record_index }),
    );
    builder.report(
        Stage::ExecutedTrade,
        &executed.outcome,
        executed
            .record_index
            .map(|record_index| Location::Observation {
                family: ObservationFamily::ExecutedTrade,
                record_index,
            }),
    );
    let result = builder.finish();
    assert_eq!(
        result.order,
        Order::First {
            divergence_index: 1
        }
    );
    assert_eq!(
        result.divergences[1].causal_key,
        Some(original.records[0].namespaced_causal_order())
    );
    assert_eq!(result.divergences[0].causal_key.unwrap().0, 90);
    let mut builder = DiagnosticsBuilder::new(&inputs);
    builder.report(
        Stage::ExecutedTrade,
        &executed.outcome,
        executed
            .record_index
            .map(|record_index| Location::Observation {
                family: ObservationFamily::ExecutedTrade,
                record_index,
            }),
    );
    builder.report::<()>(
        Stage::Reference,
        &O::Diverged(crate::observation::combined::outcome::error(
            "opaque", "legacy",
        )),
        None,
    );
    assert_eq!(
        builder.finish().order,
        Order::Unordered {
            earliest_located_index: Some(0)
        }
    );
    assert_eq!(inputs.capture(ObservationFamily::ExecutedTrade), &original);
}

#[test]
fn recorded_only_is_a_capability_limit_and_not_a_semantic_divergence() {
    use crate::observation::combined::origins::DiagnosticsBuilder;
    let (_, data) = fixture(1);
    let inputs = inputs(data);
    let mut builder = DiagnosticsBuilder::new(&inputs);
    builder.report::<()>(
        crate::combined::SemanticReplayStage::ExecutedTrade,
        &O::RecordedOnly(L::MissingColdPrefix),
        None,
    );
    let result = builder.finish();
    assert!(result.divergences.is_empty());
    assert_eq!(
        result.order,
        crate::combined::SemanticDivergenceOrder::Clean
    );
}

#[test]
fn invalid_physical_index_does_not_receive_a_synthetic_clock() {
    use crate::observation::combined::origins::DiagnosticsBuilder;
    let (_, data) = fixture(1);
    let inputs = inputs(data);
    let mut builder = DiagnosticsBuilder::new(&inputs);
    builder.report::<()>(
        crate::combined::SemanticReplayStage::RpiDepth,
        &O::Diverged(crate::observation::combined::outcome::error(
            "misleading-0",
            "legacy",
        )),
        Some(crate::combined::SemanticReplayLocation::RpiRecord {
            record_index: usize::MAX,
        }),
    );
    let result = builder.finish();
    assert_eq!(result.divergences[0].causal_key, None);
    assert_eq!(
        result.order,
        crate::combined::SemanticDivergenceOrder::Unordered {
            earliest_located_index: None
        }
    );
}

#[test]
fn untimed_native_loss_keeps_its_location_without_inventing_first_at_zero() {
    use crate::combined::{
        SemanticDivergenceOrder as Order, SemanticReplayLocation as Location,
        SemanticReplayStage as Stage,
    };
    use crate::observation::combined::{origins::DiagnosticsBuilder, rpi};
    let (_, data) = fixture(1);
    let mut inputs = inputs(data);
    let mut loss = crate::observation::rpi_depth::record_lineage(&inputs.rpi_capture.records[0]);
    loss.admission_time_us = 0;
    loss.transport_receive_time_us = 0;
    inputs.rpi_capture.records = vec![RpiDepthRecord::Loss(loss)];
    let result = rpi::reconstruct(&inputs.rpi_capture);
    assert!(matches!(result.outcome, O::Diverged(_)));
    let mut builder = DiagnosticsBuilder::new(&inputs);
    builder.report(
        Stage::RpiDepth,
        &result.outcome,
        result
            .record_index
            .map(|record_index| Location::RpiRecord { record_index }),
    );
    let result = builder.finish();
    assert_eq!(
        result.divergences[0].location,
        Some(Location::RpiRecord { record_index: 0 })
    );
    assert_eq!(result.divergences[0].causal_key, None);
    assert_eq!(
        result.order,
        Order::Unordered {
            earliest_located_index: None
        }
    );
}
