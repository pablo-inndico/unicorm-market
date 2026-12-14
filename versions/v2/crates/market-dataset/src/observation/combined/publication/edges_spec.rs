use super::{fixture::Fixture, *};
use crate::observation::{ObservationRecord, OpenInterestRecordContext, RecordedInputContext};
use v2_market_observation::*;
#[test]
fn o1_accepts_mark_received_after_current_but_by_actual_owner_assessment() {
    let f = Fixture::new();
    let mut reducer = OpenInterestReducer::new(f.oi_policy()).unwrap();
    let current = f
        .inputs
        .capture(ObservationFamily::CurrentOpenInterest)
        .records[0]
        .observation;
    let mark = f.observation(SourceRoute::MarkPrice, 9, 360, Fixture::mark_payload(104.0));
    reducer.apply(mark, 370);
    let outcome = reducer.apply(current, 370);
    let s = reducer.snapshot();
    let p = f.oi_policy();
    let row = ObservationRecord::with_open_interest(
        current,
        [s.relative_change, s.marked_quote_amount],
        OpenInterestRecordContext {
            outcome,
            freshness_us: p.freshness_us,
            max_join_skew_us: p.max_join_skew_us,
            metric_window_us: p.metric_window_us,
            relative_inputs: s.relative_inputs,
            marked_inputs: s.marked_inputs,
        },
    )
    .with_input_context(RecordedInputContext {
        recorded_at_us: 380,
        point: None,
        rpi: None,
        quality_application: None,
    });
    assert!(
        crate::observation::open_interest::context_is_valid(
            row.observation.payload,
            row.observation.header.sample,
            &row.metrics,
            row.open_interest.as_deref().copied()
        ),
        "mark360 and current350 were both consumed by assessment370"
    );
    let mut bad = row.clone();
    bad.open_interest
        .as_mut()
        .unwrap()
        .marked_inputs
        .as_mut()
        .unwrap()
        .mark
        .as_mut()
        .unwrap()
        .receive_time_us = 371;
    assert!(
        !crate::observation::open_interest::context_is_valid(
            bad.observation.payload,
            bad.observation.header.sample,
            &bad.metrics,
            bad.open_interest.as_deref().copied()
        ),
        "mark after actual assessment must remain invalid"
    );
}
#[test]
fn unsupported_qualification_and_missing_recorded_policy_remain_unknown() {
    let mut f = Fixture::new();
    f.observed
        .publication_qualification
        .as_mut()
        .unwrap()
        .schema_version += 1;
    assert_eq!(f.run().basis, O::RecordedOnly(L::MissingPublicationContext));
    f.observed
        .publication_qualification
        .as_mut()
        .unwrap()
        .schema_version = PUBLICATION_QUALIFICATION_SCHEMA;
    f.data_mut(ObservationFamily::ReferencePrice).records[0].reference = None;
    assert!(matches!(f.run().premium, O::RecordedOnly(_)));
}
#[test]
fn a_selected_input_available_after_root_is_divergent_only_for_its_dependants() {
    let mut f = Fixture::new();
    f.data_mut(ObservationFamily::ReferencePrice).records[1]
        .input_context
        .as_mut()
        .unwrap()
        .recorded_at_us = 1001;
    let r = f.run();
    assert!(matches!(r.oi_marked, O::Diverged(_)));
    assert!(matches!(r.oi_relative, O::ConditionalPublication(_)));
    assert!(matches!(r.premium, O::ConditionalPublication(_)));
}
#[test]
fn observed_input_identity_and_complete_settings_cannot_be_relabelled() {
    let mut f = Fixture::new();
    f.observed.settings_fingerprint += 1;
    assert!(matches!(f.run().premium, O::Diverged(_)));
}

#[test]
fn a_terminal_mark_older_than_the_known_current_mark_is_rejected() {
    let mut f = Fixture::new();
    let old = f.observation(SourceRoute::MarkPrice, 9, 250, Fixture::mark_payload(90.0));
    let mut row = f.inputs.capture(ObservationFamily::ReferencePrice).records[0].clone();
    row.observation = old;
    row.reference.as_mut().unwrap().admission = ReferenceAdmission::new(250, 9).unwrap();
    f.push(row);
    let observed = f.observed.open_interest.as_mut().unwrap();
    observed.marked_inputs.as_mut().unwrap().mark = Some(old.header.sample);
    observed.marked_quote_amount.value = Some(1080.0);
    assert!(
        matches!(f.run().oi_marked, O::Diverged(_)),
        "a same-source regressed mark would be refused by the actual owner"
    );
}
#[test]
fn an_unchanged_terminal_mark_remains_a_valid_selected_input() {
    let mut f = Fixture::new();
    let original = f.inputs.capture(ObservationFamily::ReferencePrice).records[0]
        .observation
        .header
        .sample;
    let observed = f.observed.open_interest.as_mut().unwrap();
    observed.marked_inputs.as_mut().unwrap().mark = Some(original);
    observed.marked_quote_amount.value = Some(1224.0);
    assert!(matches!(f.run().oi_marked, O::ConditionalPublication(_)));
}
#[test]
fn a_later_unselected_rpi_suffix_does_not_change_the_observed_prefix() {
    let mut f = Fixture::new();
    let mut row = f.inputs.capture(ObservationFamily::ExecutedTrade).records[1].clone();
    row.observation.header.sample.provider_sequence = 2;
    row.observation.header.sample.event_time_us = 700;
    row.observation.header.sample.receive_time_us = 700;
    row.reference.as_mut().unwrap().admission = ReferenceAdmission::new(700, 8).unwrap();
    let c = row.input_context.as_mut().unwrap();
    c.recorded_at_us = 800;
    c.rpi.as_mut().unwrap().application_ordinal = Some(2);
    for m in &mut row.metrics {
        m.observed_at_us = 700;
    }
    row.metrics[0].value = Some(7.0);
    f.push(row);
    assert!(matches!(
        super::super::executed::reconstruct_selected(
            f.inputs.capture(ObservationFamily::ExecutedTrade),
            &f.settings,
            f.observed
                .publication_qualification
                .as_ref()
                .unwrap()
                .executed_trade
                .unwrap()
                .input
                .unwrap(),
            1000
        )
        .outcome,
        O::Reconstructed(_)
    ));
    assert!(matches!(f.run().rpi_quantity, O::ConditionalPublication(_)));
}
#[test]
fn market_publication_participates_in_the_existing_assessment_preflight() {
    let f = Fixture::new();
    let request = super::super::SemanticReplayRequest {
        assessed_at_us: Some(999),
        market_publication: Some(MarketPublicationContext {
            observed: Arc::new(f.observed),
        }),
        ..Default::default()
    };
    let error = super::super::input::assess(&f.inputs, &request).unwrap_err();
    assert_eq!(error.first_divergent_input, "publication/market");
}
#[test]
fn observed_publication_failures_retain_typed_original_input_origins() {
    let mut f = Fixture::new();
    f.observed
        .open_interest
        .as_mut()
        .unwrap()
        .marked_quote_amount
        .value = Some(999.0);
    let result = f.run();
    let mut diagnostics = super::super::origins::DiagnosticsBuilder::new(&f.inputs);
    report(&result, &mut diagnostics);
    let diagnostics = diagnostics.finish();
    assert_eq!(diagnostics.divergences.len(), 1);
    assert_eq!(
        diagnostics.divergences[0].stage,
        super::super::SemanticReplayStage::OiMarkedPublication
    );
    assert_eq!(
        diagnostics.divergences[0].location,
        Some(super::super::SemanticReplayLocation::Observation {
            family: ObservationFamily::CurrentOpenInterest,
            record_index: 1
        })
    );
    assert!(matches!(
        diagnostics.order,
        super::super::SemanticDivergenceOrder::First { .. }
    ));
}
