mod explanation_common;
use explanation_common::*;
use std::{sync::Arc, time::Instant};
use v2_analysis_contracts::*;
use v2_market_analysis::*;

#[test]
fn conflict_and_unadmitted_range_remain_independent_with_exact_native_references() {
    let mut f = fixture();
    f.opportunity =
        Arc::new(OpportunitySnapshot::unavailable(&f.context, InputReason::NotAdmitted).unwrap());
    let e = explain(&f);
    assert!(Arc::ptr_eq(&e.settings, &f.context.settings));
    assert!(Arc::ptr_eq(&e.input, &f.input));
    assert!(Arc::ptr_eq(e.thesis.as_ref().unwrap(), &f.thesis));
    assert_eq!(e.agreement, Some(ThesisAgreement::Conflict));
    assert_eq!(e.opportunity_reason, InputReason::NotAdmitted);
    assert_eq!(e.rows[1].code, "BOOK_FLOW_CONFLICT");
    assert_eq!(e.rows[4].code, "BOOK_FLOW_CONFLICT");
    assert!(!e.rows.iter().any(|r| r.model_input));
    assert!(e.model().is_none());
    assert!(std::ptr::eq(
        e.reading(BaselineMetric::DepthImbalance).unwrap(),
        &f.thesis.selection.metrics[1]
    ));
    validate_explanation(&e, &f.input, None, None, &f.context).unwrap();
}

#[test]
fn agreement_zero_and_missing_preserve_distinct_precomputed_reasons() {
    for flow in [Some(0.5), Some(0.), None] {
        let mut f = fixture();
        let n = Arc::make_mut(&mut f.input);
        Arc::make_mut(&mut n.evidence.as_mut().unwrap().snapshot)
            .executed_flow
            .metrics[0]
            .value = flow;
        f.thesis = Arc::new(describe_thesis(f.input.clone(), &f.context).unwrap());
        let e = explain_analysis(
            f.input.clone(),
            Some(&f.thesis),
            None,
            None,
            None,
            &f.context,
        )
        .unwrap();
        let expected = match flow {
            Some(0.) => "NO_JOINT_DIRECTION",
            Some(_) => "BOOK_FLOW_AGREE",
            None => "INDEPENDENT_READING",
        };
        assert_eq!(e.rows[1].code, expected);
        if flow.is_none() {
            assert_eq!(e.rows[4].code, "MISSING_INPUT");
            assert_eq!(
                e.reading(BaselineMetric::ExecutedImbalance).unwrap().value,
                None
            );
        }
        assert_eq!(e.rows[5].code, "CONTEXT_ONLY");
    }
}

#[test]
fn model_version_and_required_inputs_are_exact_without_directional_attribution() {
    let f = fixture();
    let e = explain(&f);
    let expected = f.opportunity.analysis().unwrap().model.as_ref().unwrap();
    assert!(std::ptr::eq(e.model().unwrap(), expected));
    assert!(e.rows[..4].iter().all(|r| r.model_input));
    assert!(e.rows[4..].iter().all(|r| !r.model_input));
    assert_eq!(e.rows[5].relation, ThesisRelation::Context);
    assert_eq!(
        e.reading(BaselineMetric::LiquidityPairChange)
            .unwrap()
            .value,
        Some(42.)
    );
    assert_eq!(
        e.expires_at_us,
        Some(
            f.thesis
                .expires_at_us
                .min(f.opportunity.expires_at_us().unwrap())
        )
    );
    validate_explanation(&e, &f.input, Some(&f.manifest), Some(&f.vector), &f.context).unwrap();
}

#[test]
fn model_only_explanation_does_not_invent_joint_agreement_or_unselected_evidence() {
    let f = fixture();
    let e = explain_analysis(
        f.input.clone(),
        None,
        Some(&f.opportunity),
        Some(&f.manifest),
        Some(&f.vector),
        &f.context,
    )
    .unwrap();
    assert_eq!(e.agreement, None);
    assert_eq!(e.thesis_reason, InputReason::MissingInput);
    assert!(e.rows[..4].iter().all(|r| r.code == "MODEL_INPUT"));
    assert_eq!(e.rows[4].code, "MISSING_INPUT");
    assert!(e.reading(BaselineMetric::ExecutedImbalance).is_none());
}

#[test]
fn current_failure_degrades_only_its_section_and_old_explanations_invalidate() {
    let mut f = fixture();
    let old = explain(&f);
    f.context.sources[1].generation += 1;
    assert_eq!(
        validate_explanation(
            &old,
            &f.input,
            Some(&f.manifest),
            Some(&f.vector),
            &f.context
        )
        .unwrap_err(),
        InputReason::GenerationChanged
    );
    let fresh = explain(&f);
    assert_eq!(fresh.thesis_reason, InputReason::GenerationChanged);
    assert_eq!(fresh.opportunity_reason, InputReason::None);
    assert_eq!(fresh.rows[1].code, "MODEL_INPUT");
    assert_eq!(fresh.rows[4].code, "GENERATION_CHANGED");
    validate_explanation(
        &fresh,
        &f.input,
        Some(&f.manifest),
        Some(&f.vector),
        &f.context,
    )
    .unwrap();
    f.context.as_of_us = old.expires_at_us.unwrap() + 1;
    let stale = explain(&f);
    assert!(stale.model().is_none());
    assert!(stale.rows.iter().all(|r| r.reason != InputReason::None));
    assert!(stale.rows.iter().all(|r| stale.reading(r.metric).is_none()));
    validate_explanation(&stale, &f.input, None, None, &f.context).unwrap();
}

#[test]
fn equal_value_settings_input_substitution_and_row_tampering_are_rejected() {
    let f = fixture();
    let mut e = explain(&f);
    let mut wrong = f.context.clone();
    wrong.settings = Arc::new((*wrong.settings).clone());
    assert_eq!(
        validate_explanation(&e, &f.input, Some(&f.manifest), Some(&f.vector), &wrong).unwrap_err(),
        InputReason::ForeignSettings
    );
    assert_eq!(
        validate_explanation(
            &e,
            &Arc::new((*f.input).clone()),
            Some(&f.manifest),
            Some(&f.vector),
            &f.context
        )
        .unwrap_err(),
        InputReason::MissingProvenance
    );
    e.rows[1].code = "BOOK_FLOW_AGREE";
    assert_eq!(
        validate_explanation(&e, &f.input, Some(&f.manifest), Some(&f.vector), &f.context)
            .unwrap_err(),
        InputReason::WrongDefinition
    );
    let substitute = Arc::new((*f.vector).clone());
    let e = explain_analysis(
        f.input.clone(),
        Some(&f.thesis),
        Some(&f.opportunity),
        Some(&f.manifest),
        Some(&substitute),
        &f.context,
    )
    .unwrap();
    assert_eq!(e.opportunity_reason, InputReason::MissingProvenance);
    assert_eq!(e.rows[1].code, "BOOK_FLOW_CONFLICT");
    assert!(e.model().is_none());
}

#[test]
fn retained_ownership_and_previous_turn_count_stay_bounded() {
    let mut f = fixture();
    let e = explain(&f);
    f.context.available_bytes = e.requested_bytes;
    explain(&f);
    f.context.available_bytes -= 1;
    assert_eq!(
        explain_analysis(
            f.input.clone(),
            Some(&f.thesis),
            Some(&f.opportunity),
            Some(&f.manifest),
            Some(&f.vector),
            &f.context
        )
        .unwrap_err(),
        InputReason::Capacity
    );
    f.context.available_bytes = ANALYSIS_TOTAL_BYTES;
    let refs = Arc::strong_count(&f.thesis);
    let start = Instant::now();
    let mut times = Vec::with_capacity(2000);
    for _ in 0..2000 {
        let t = Instant::now();
        let _ = explain(&f);
        times.push(t.elapsed().as_micros());
    }
    assert_eq!(Arc::strong_count(&f.thesis), refs);
    times.sort_unstable();
    eprintln!(
        "EXPLANATION samples=2000 p50_us={} p95_us={} p99_us={} max_us={} requested_bytes={} wall_us={}",
        times[999],
        times[1899],
        times[1979],
        times[1999],
        e.requested_bytes,
        start.elapsed().as_micros()
    );
    assert!(start.elapsed().as_secs() < 20);
    assert!(times[1899] < 5000 && times[1979] < 10000);
}

#[test]
fn regression_explanation_assessment_follows_input_and_retained_section_clocks() {
    for case in 0..3 {
        let mut f = fixture();
        f.context.as_of_us += 10;
        if case == 1 {
            f.opportunity = Arc::new(
                OpportunitySnapshot::from_analysis(
                    f.opportunity.analysis(),
                    ForecastHorizon::ElapsedTime {
                        duration_us: f.manifest.identity.horizon_us,
                    },
                    Some(&f.manifest),
                    Some(&f.vector),
                    &f.context,
                )
                .unwrap(),
            );
        } else if case == 2 {
            f.thesis = Arc::new(describe_thesis(f.input.clone(), &f.context).unwrap());
        }
        let mut e = explain(&f);
        validate_explanation(&e, &f.input, Some(&f.manifest), Some(&f.vector), &f.context).unwrap();
        e.assessed_at_us = if case == 0 {
            f.input.assessed_at_us - 1
        } else {
            f.context.as_of_us - 1
        };
        assert_eq!(
            validate_explanation(&e, &f.input, Some(&f.manifest), Some(&f.vector), &f.context)
                .unwrap_err(),
            InputReason::FutureInput,
            "clock case {case}"
        );
    }
}

#[cfg(feature = "operator-wire")]
#[test]
fn regression_wire_rejects_contradictory_agreement_and_missing_required_model_rows() {
    use v2_analysis_contracts::operator_explanation::*;
    let f = fixture();
    let view = project_explanation(&explain(&f)).unwrap();
    let mut agreement = view.clone();
    agreement.agreement = Some("BID_HEAVY_WITH_BUYS".into());
    let label = explanation_relation(ThesisRelation::Supporting);
    agreement.thesis_code = label.0.into();
    agreement.thesis_text = label.1.into();
    let mut required = view;
    let label = explanation_reason(InputReason::MissingInput);
    required.rows[0].reason = label.0.into();
    required.rows[0].code = label.0.into();
    required.rows[0].text = label.1.into();
    required.rows[0].relation = "UNAVAILABLE".into();
    required.rows[0].value_bits = None;
    required.rows[0].source = None;
    required.rows[0].scope = None;
    let agreement_rejected = encode_explanation(&agreement).is_err();
    let required_rejected = encode_explanation(&required).is_err();
    assert!(
        agreement_rejected && required_rejected,
        "agreement_rejected={agreement_rejected}, required_rejected={required_rejected}"
    );
}

#[cfg(feature = "operator-wire")]
#[test]
fn backend_explanation_survives_bounded_operator_roundtrip_without_domain_recalculation() {
    use v2_analysis_contracts::operator_explanation::*;
    let mut f = fixture();
    for flow in [Some(-0.5), Some(0.5), None] {
        Arc::make_mut(
            &mut Arc::make_mut(&mut f.input)
                .evidence
                .as_mut()
                .unwrap()
                .snapshot,
        )
        .executed_flow
        .metrics[0]
            .value = flow;
        f.thesis = Arc::new(describe_thesis(f.input.clone(), &f.context).unwrap());
        let e = explain_analysis(
            f.input.clone(),
            Some(&f.thesis),
            None,
            None,
            None,
            &f.context,
        )
        .unwrap();
        let view = project_explanation(&e).unwrap();
        let encoded = encode_explanation(&view).unwrap();
        assert_eq!(decode_explanation(&encoded).unwrap(), view);
        assert_eq!(
            view.rows[1].unit,
            BaselineMetric::DepthImbalance.contract().unit
        );
        let unknown = String::from_utf8(encoded)
            .unwrap()
            .replace("\"ratio\"", "\"unknown_unit\"");
        assert!(decode_explanation(unknown.as_bytes()).is_err());
        assert_eq!(view.rows[1].code, e.rows[1].code);
        assert_eq!(view.rows[4].value_bits, flow.map(f64::to_bits));
        assert_eq!(view.source_revision, f.context.settings.revision());
    }
    let f = fixture();
    let e = explain(&f);
    let view = project_explanation(&e).unwrap();
    assert_eq!(
        view.model.as_ref().unwrap().version,
        e.model().unwrap().version
    );
    assert_eq!(view.rows[1].source.as_ref().unwrap().sequence, 20);
    assert_eq!(view.rows[1].scope.as_ref().unwrap().bid_levels, Some(1000));
    let mut bad = view.clone();
    bad.rows[1].code = "MADE_UP_PROBABILITY".into();
    assert!(encode_explanation(&bad).is_err());
    let mut bad = view;
    bad.schema_version += 1;
    assert_eq!(
        encode_explanation(&bad).unwrap_err(),
        InputReason::UnsupportedSchema
    );
    assert_eq!(
        decode_explanation(&vec![b' '; EXPLANATION_WIRE_MAX_BYTES + 1]).unwrap_err(),
        InputReason::Capacity
    );
}
