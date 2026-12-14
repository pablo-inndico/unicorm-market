use super::*;
use crate::{
    ObservationRecord,
    combined::{ReplayLimitation as L, SemanticOutcome as O, SemanticReplayRequest as Request},
};
#[path = "combined_semantic_spec/fixture_spec.rs"]
mod fixture_spec;
#[path = "combined_semantic_spec/positioning_spec.rs"]
mod positioning_spec;
#[path = "combined_semantic_spec/rpi_spec.rs"]
mod rpi_spec;
use fixture_spec::{Capture, liquidation, reference};
#[path = "combined_semantic_spec/clock_spec.rs"]
mod clock_spec;
#[path = "combined_semantic_spec/compatibility_spec.rs"]
mod compatibility_spec;

#[test]
fn a_later_raw_reference_input_cannot_disappear_from_semantic_coverage() {
    let mut c = Capture::new();
    c.record(reference(&c));
    c.record(ObservationRecord::from(observation(
        &c.settings,
        ObservationFamily::ReferencePrice,
        2,
        200,
    )));
    c.close();
    assert_eq!(
        c.replay(Request::default()).unwrap().reference,
        O::RecordedOnly(L::MissingReducerContext)
    );
}

#[test]
fn reference_pair_and_recorded_policy_must_match_the_complete_settings() {
    for foreign_pair in [false, true] {
        let mut c = Capture::new();
        let pair = if foreign_pair { "ETHUSDT" } else { "BTCUSDT" };
        let stale = c.settings.candidate().stale_after_us + u64::from(!foreign_pair);
        c.record(fixture_spec::reference_with(&c, pair, stale));
        c.close();
        let result = c.replay(Request::default()).unwrap();
        let O::Diverged(error) = result.reference else {
            panic!("foreign Settings policy/pair was certified");
        };
        assert!(error.reason.contains("Settings"));
    }
}

#[test]
fn a_loss_only_trade_capture_is_recorded_only_rather_than_absent() {
    let mut c = Capture::new();
    c.loss(ObservationFamily::ExecutedTrade, 200);
    c.close();
    assert_eq!(
        c.replay(Request::default()).unwrap().executed_trade,
        O::RecordedOnly(L::UnresolvedLossScope)
    );
}

#[test]
fn empty_companions_are_absent_and_the_complete_settings_arc_is_retained() {
    let mut c = Capture::new();
    c.close();
    let result = c.replay(Request::default()).unwrap();
    assert!(std::sync::Arc::ptr_eq(&result.settings, &c.settings));
    assert_eq!(result.base_capture_run_id, c.id);
    assert_eq!(result.items.len(), 1);
    assert_eq!(result.captures.len(), ObservationFamily::ALL.len());
    assert_eq!(result.reference, O::Absent);
    assert_eq!(result.open_interest, O::Absent);
    assert_eq!(result.liquidation, O::Absent);
    assert_eq!(result.global_account, O::Absent);
    assert_eq!(result.top_account, O::Absent);
    assert_eq!(result.top_position, O::Absent);
    assert_eq!(result.rpi_depth, O::Absent);
    assert_eq!(result.executed_trade, O::Absent);
}

#[test]
fn contextual_liquidation_matches_standalone_while_legacy_refusal_is_unchanged() {
    let mut c = Capture::new();
    let row = liquidation(&c);
    let expected = row.liquidation.as_ref().unwrap().result;
    c.record(row);
    c.close();
    let standalone = crate::replay_liquidation_family(&c.root, &c.id, &c.settings)
        .unwrap()
        .unwrap();
    assert_eq!(standalone, expected);
    let result = c.replay(Request::default()).unwrap();
    assert_eq!(result.liquidation, O::Reconstructed(standalone));
    assert_eq!(result.assessed_at_us, expected.assessed_at_us);
    assert_eq!(result.items[1].receive_time_us(), 1_000);
    let error = replay_with_observations(
        &c.base,
        &c.root,
        c.settings.revision(),
        c.settings.fingerprint(),
    )
    .unwrap_err();
    assert!(error.reason.contains("requires full Settings"));
}

#[test]
fn reference_compares_input_time_then_refreshes_at_the_requested_assessment() {
    let mut c = Capture::new();
    let row = reference(&c);
    let input = row.observation;
    let old = crate::replay_reference_records(std::slice::from_ref(&row))
        .unwrap()
        .unwrap();
    c.record(row);
    c.close();
    let full = c.replay(Request::default()).unwrap();
    assert_eq!(
        full.assessed_at_us, 110,
        "scheduled funding does not advance capture time"
    );
    assert_eq!(full.reference, O::Reconstructed(old));
    let late_at = 101 + c.settings.candidate().stale_after_us;
    let late = c
        .replay(Request {
            assessed_at_us: Some(late_at),
            ..Request::default()
        })
        .unwrap();
    let O::Reconstructed(snapshot) = late.reference else {
        panic!("verified reference");
    };
    assert_eq!(snapshot.published_at_us, late_at);
    assert_eq!(
        snapshot.mark_index_premium.metric.availability,
        ObservationAvailability::Stale
    );
    assert_eq!(snapshot.mark_index_premium.metric.value, None);
    let recorded = late
        .items
        .iter()
        .find_map(|r| match r {
            crate::CausalReplayItem::Observation(row) => Some(row.observation),
            _ => None,
        })
        .unwrap();
    assert_eq!(recorded, input);
}

#[test]
fn legacy_zero_total_trade_metrics_remain_raw_without_invented_semantic_proof() {
    let mut c = Capture::new();
    let mut input = observation(&c.settings, ObservationFamily::ExecutedTrade, 7, 1_005);
    input.payload = ObservationPayload::ExecutedTradeRpi {
        side: TradeSide::Buy,
        buyer_is_maker: false,
        price: 100.0,
        total_quantity: 0.0,
        non_rpi_quantity: Some(0.0),
    };
    let mut reducer =
        RpiExecutedReducer::new(c.settings.operation_profile().policy.fast_window_us, 8).unwrap();
    reducer.apply(RpiExecutedTrade {
        sequence: 7,
        receive_time_us: 1_005,
        total_quantity: 0.0,
        non_rpi_quantity: Some(0.0),
    });
    let values = reducer.snapshot();
    let row = ObservationRecord::with_metrics(
        input,
        vec![values.quantity, values.share].into_boxed_slice(),
    );
    c.record(row.clone());
    c.close();
    let old = replay_with_observations(
        &c.base,
        &c.root,
        c.settings.revision(),
        c.settings.fingerprint(),
    )
    .unwrap();
    let new = c.replay(Request::default()).unwrap();
    assert_eq!(new.items, old.items);
    assert_eq!(
        new.executed_trade,
        O::RecordedOnly(L::MissingReducerContext)
    );
    let retained = new
        .items
        .iter()
        .find_map(|item| match item {
            crate::CausalReplayItem::Observation(value) => Some(value),
            _ => None,
        })
        .unwrap();
    assert_eq!(retained, &row);
}

#[test]
fn finite_formula_divergence_keeps_the_existing_precise_liquidation_path() {
    let mut c = Capture::new();
    let mut row = liquidation(&c);
    row.liquidation.as_mut().unwrap().result.sides[1].notional = Some(777.0);
    c.record(row);
    c.close();
    let result = c.replay(Request::default()).unwrap();
    let O::Diverged(error) = result.liquidation else {
        panic!("finite amount must be recomputed");
    };
    assert!(
        error
            .first_divergent_input
            .contains("1/result.sides[1].notional"),
        "{error:?}"
    );
    assert!(
        result
            .items
            .iter()
            .any(|r| matches!(r, crate::CausalReplayItem::Base(_)))
    );
    assert_eq!(result.rpi_depth, O::Absent);
}

#[test]
fn foreign_complete_settings_are_rejected_at_the_base_manifest() {
    let mut c = Capture::new();
    c.close();
    let mut candidate = c.settings.candidate().clone();
    candidate.leverage = 2.0;
    let other = SettingsPort::new().apply(candidate).unwrap();
    let error =
        crate::combined::replay_capture(&c.base, &c.root, other, Request::default()).unwrap_err();
    assert!(error.reason.contains("base capture Settings differ"));
}

#[test]
fn loss_in_a_positioning_family_leaves_liquidation_and_base_reconstruction_intact() {
    let mut c = Capture::new();
    let row = liquidation(&c);
    let expected = row.liquidation.as_ref().unwrap().result;
    c.record(row);
    c.loss(ObservationFamily::GlobalAccountRatio, 900);
    c.close();
    let result = c.replay(Request::default()).unwrap();
    assert_eq!(result.liquidation, O::Reconstructed(expected));
    assert_eq!(
        result.global_account,
        O::RecordedOnly(L::UnresolvedLossScope)
    );
    assert_eq!(
        result.global_account_publication,
        O::RecordedOnly(L::MissingPublicationContext)
    );
    let capture = &result
        .captures
        .iter()
        .find(|(f, _)| *f == ObservationFamily::GlobalAccountRatio)
        .unwrap()
        .1;
    assert_eq!(capture.losses.len(), 1);
    assert_eq!(capture.losses[0].receive_time_us, 900);
    assert!(crate::verify_capture_run(&c.base).complete);
}

#[path = "combined_semantic_spec/family_origins_spec.rs"]
mod family_origins_spec;

fn assert_single(
    result: &crate::combined::SemanticCaptureReplay,
    stage: crate::combined::SemanticReplayStage,
    family: ObservationFamily,
    record_index: usize,
) {
    assert_eq!(result.diagnostics.divergences.len(), 1);
    assert_eq!(result.diagnostics.divergences[0].stage, stage);
    assert_eq!(
        result.diagnostics.divergences[0].location,
        Some(crate::combined::SemanticReplayLocation::Observation {
            family,
            record_index
        })
    );
    assert_eq!(
        result.diagnostics.order,
        crate::combined::SemanticDivergenceOrder::First {
            divergence_index: 0
        }
    );
}

#[path = "combined_semantic_spec/oi_causal_spec.rs"]
mod oi_causal_spec;

#[path = "combined_semantic_spec/distribution_capture_spec.rs"]
mod distribution_capture_spec;
