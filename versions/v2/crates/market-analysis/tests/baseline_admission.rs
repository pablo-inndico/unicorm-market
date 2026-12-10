#[path = "../../../fixtures/baseline-input.rs"]
mod baseline_common;
use baseline_common::*;
use std::sync::Arc;
use v2_analysis_contracts::*;
use v2_market_analysis::*;
use v2_runtime_core::*;
#[test]
fn six_native_slots_keep_values_scopes_and_exact_input_authority() {
    let (i, c) = fixture();
    let before = i.context.as_ref().unwrap().snapshot.clone();
    let s = admit_analysis_inputs(i.clone(), &c).unwrap();
    assert!(Arc::ptr_eq(&s.input, &i));
    assert!(Arc::ptr_eq(&s.input.settings, &c.settings));
    assert!(Arc::ptr_eq(&before, &i.context.as_ref().unwrap().snapshot));
    let b1 = select_baseline_features(s.clone(), &FeatureSchema::b1(), &c).unwrap();
    assert_eq!(b1.values, vec![2., 0.25, 3., 3.]);
    let c1 = select_baseline_features(s, &FeatureSchema::c1(), &c).unwrap();
    assert_eq!(c1.values, vec![2., 0.25, 3., 3., -0.5, 42.]);
    let scope = c1.selection.metrics[5].scope.unwrap();
    assert_eq!(scope.previous_sequence, Some(19));
    assert_eq!(
        c1.selection.metrics[5].contract.meaning,
        NativeMeaning::LatestBookPair
    );
}
#[test]
fn missing_required_evidence_rejects_c1_without_erasing_b1() {
    let (mut i, c) = fixture();
    Arc::make_mut(&mut i).evidence = None;
    let s = admit_analysis_inputs(i, &c).unwrap();
    assert!(select_baseline_features(s.clone(), &FeatureSchema::b1(), &c).is_ok());
    assert_eq!(s.metrics[4].reason, InputReason::MissingInput);
    assert_eq!(
        select_baseline_features(s, &FeatureSchema::c1(), &c).unwrap_err(),
        InputReason::MissingInput
    );
}
#[test]
fn future_clock_foreign_allocation_schema_and_budget_are_distinct() {
    let (i, mut c) = fixture();
    c.as_of_us = NOW - 1;
    assert_eq!(
        admit_analysis_inputs(i.clone(), &c).unwrap_err(),
        InputReason::FutureInput
    );
    c.as_of_us = NOW;
    c.settings = Arc::new((*c.settings).clone());
    assert_eq!(
        admit_analysis_inputs(i.clone(), &c).unwrap_err(),
        InputReason::ForeignSettings
    );
    c.settings = i.settings.clone();
    c.available_bytes = 1;
    assert_eq!(
        admit_analysis_inputs(i, &c).unwrap_err(),
        InputReason::Capacity
    );
    let (mut i, c) = fixture();
    Arc::make_mut(&mut i).schema_version = 2;
    assert_eq!(
        admit_analysis_inputs(i, &c).unwrap_err(),
        InputReason::UnsupportedSchema
    );
}
#[test]
fn finite_but_warming_stale_or_wrong_unit_is_not_a_predictor() {
    for (mode, want) in [
        (0, InputReason::Warming),
        (1, InputReason::WrongUnit),
        (2, InputReason::NonFinite),
        (3, InputReason::Discontinuous),
    ] {
        let (mut i, c) = fixture();
        let e = Arc::make_mut(&mut i).evidence.as_mut().unwrap();
        let f = &mut Arc::make_mut(&mut e.snapshot).executed_flow;
        match mode {
            0 => {
                f.authority = EvidenceAuthority::Warming;
                f.quality.warmup_complete = false;
            }
            1 => f.metrics[0].unit = MeasurementUnit::BasisPoints,
            2 => f.metrics[0].value = Some(f64::NAN),
            _ => f.quality.loss_count = 1,
        }
        let s = admit_analysis_inputs(i, &c).unwrap();
        assert_eq!(s.metrics[4].reason, want);
        assert!(s.metrics[4].value.is_none());
        assert!(select_baseline_features(s, &FeatureSchema::b1(), &c).is_ok());
    }
    let (i, mut c) = fixture();
    c.as_of_us += c.settings.candidate().stale_after_us + 1;
    let s = admit_analysis_inputs(i, &c).unwrap();
    assert_eq!(s.metrics[0].reason, InputReason::Stale);
}
#[test]
fn source_generation_window_epoch_pair_and_skew_cannot_be_substituted() {
    for (mode, want) in [
        (0, InputReason::GenerationChanged),
        (1, InputReason::MissingProvenance),
        (2, InputReason::GenerationChanged),
        (3, InputReason::SkewExceeded),
    ] {
        let (mut i, mut c) = fixture();
        let view = Arc::make_mut(&mut i);
        match mode {
            0 => c.sources[2].generation = 2,
            1 => {
                view.evidence
                    .as_mut()
                    .unwrap()
                    .liquidity
                    .as_mut()
                    .unwrap()
                    .previous = None
            }
            2 => {
                Arc::make_mut(
                    view.evidence
                        .as_mut()
                        .unwrap()
                        .liquidity
                        .as_mut()
                        .unwrap()
                        .previous
                        .as_mut()
                        .unwrap(),
                )
                .current
                .generation = 2
            }
            _ => {
                let e = view.evidence.as_mut().unwrap();
                let l = e.liquidity.as_mut().unwrap();
                let src = Arc::make_mut(&mut l.current);
                src.received_at_us -= 2000000;
                src.event_at_us -= 2000000;
                let f = &mut Arc::make_mut(&mut e.snapshot).liquidity;
                f.receive_time_us -= 2000000;
                f.event_time_us -= 2000000;
                f.freshness_us = 2000000;
                f.quality.freshness_us = 2000000;
                Arc::make_mut(l.previous.as_mut().unwrap()).received_at_us -= 2000000;
                Arc::make_mut(l.previous.as_mut().unwrap()).event_at_us -= 2000000;
            }
        }
        let s = admit_analysis_inputs(i, &c).unwrap();
        assert_eq!(s.metrics[5].reason, want);
        assert!(select_baseline_features(s, &FeatureSchema::b1(), &c).is_ok());
    }
}
#[test]
fn absent_history_lineage_and_invalid_book_do_not_create_flat_history() {
    let (mut i, c) = fixture();
    let cx = Arc::make_mut(&mut i).context.as_mut().unwrap();
    Arc::make_mut(cx.source.as_mut().unwrap()).window_generation = None;
    let s = admit_analysis_inputs(i, &c).unwrap();
    assert_eq!(s.metrics[2].reason, InputReason::MissingProvenance);
    assert_eq!(s.metrics[0].value, Some(2.));
    let (mut i, c) = fixture();
    let cx = Arc::make_mut(&mut i).context.as_mut().unwrap();
    let native = Arc::make_mut(&mut cx.snapshot);
    native.fast.valid_book = false;
    native.fast.spread_bps = Some(0.);
    let s = admit_analysis_inputs(i, &c).unwrap();
    assert_eq!(s.metrics[0].reason, InputReason::InvalidBook);
    assert!(select_baseline_features(s, &FeatureSchema::b0(), &c).is_err());
}
#[test]
fn selected_slots_cannot_be_reused_after_source_rollover_or_expiry() {
    let (i, mut c) = fixture();
    let s = admit_analysis_inputs(i, &c).unwrap();
    c.sources[0].generation += 1;
    assert_eq!(
        select_baseline_features(s.clone(), &FeatureSchema::b1(), &c).unwrap_err(),
        InputReason::GenerationChanged
    );
    c.sources[0].generation -= 1;
    c.as_of_us += c.settings.candidate().stale_after_us + 1;
    assert_eq!(
        select_baseline_features(s, &FeatureSchema::b1(), &c).unwrap_err(),
        InputReason::Stale
    );
}
#[test]
fn unknown_provenance_and_foreign_section_settings_remain_local() {
    let (mut i, c) = fixture();
    let cx = Arc::make_mut(&mut i).context.as_mut().unwrap();
    cx.source = None;
    let s = admit_analysis_inputs(i, &c).unwrap();
    assert_eq!(s.metrics[0].reason, InputReason::MissingProvenance);
    assert_eq!(s.metrics[4].value, Some(-0.5));
    let (mut i, c) = fixture();
    let ep = Arc::make_mut(&mut i).evidence.as_mut().unwrap();
    ep.settings = Arc::new((*ep.settings).clone());
    let s = admit_analysis_inputs(i, &c).unwrap();
    assert_eq!(s.metrics[4].reason, InputReason::ForeignSettings);
    assert!(select_baseline_features(s, &FeatureSchema::b1(), &c).is_ok());
}
#[test]
fn prior_pair_clocks_are_causal_and_rejected_context_does_not_erase_flow() {
    let (mut i, c) = fixture();
    let p = Arc::make_mut(
        Arc::make_mut(&mut i)
            .evidence
            .as_mut()
            .unwrap()
            .liquidity
            .as_mut()
            .unwrap()
            .previous
            .as_mut()
            .unwrap(),
    );
    p.calculated_at_us = p.published_at_us + 1;
    let s = admit_analysis_inputs(i, &c).unwrap();
    assert_eq!(s.metrics[5].reason, InputReason::FutureInput);
    let (mut i, c) = fixture();
    let cx = Arc::make_mut(&mut i).context.as_mut().unwrap();
    cx.settings = Arc::new((*cx.settings).clone());
    Arc::make_mut(cx.source.as_mut().unwrap()).received_at_us -= 2000000;
    let s = admit_analysis_inputs(i, &c).unwrap();
    assert_eq!(s.metrics[0].reason, InputReason::ForeignSettings);
    assert_eq!(s.metrics[4].value, Some(-0.5));
}
#[test]
fn combined_required_sources_must_fit_one_skew_budget() {
    let (mut i, c) = fixture();
    let view = Arc::make_mut(&mut i);
    let cp = view.context.as_mut().unwrap();
    let src = Arc::make_mut(cp.source.as_mut().unwrap());
    src.received_at_us -= 1000000;
    src.event_at_us -= 1000000;
    let n = Arc::make_mut(&mut cp.snapshot);
    n.latest_source_age_us = 1000000;
    n.fast.latest_source_age_us = 1000000;
    n.slow.latest_source_age_us = 1000000;
    let ep = view.evidence.as_mut().unwrap();
    let flow = Arc::make_mut(&mut ep.executed.as_mut().unwrap().current);
    flow.received_at_us -= 2000000;
    flow.event_at_us -= 2000000;
    let f = &mut Arc::make_mut(&mut ep.snapshot).executed_flow;
    f.receive_time_us -= 2000000;
    f.event_time_us -= 2000000;
    f.freshness_us = 2000000;
    f.quality.freshness_us = 2000000;
    let selected = admit_analysis_inputs(i, &c).unwrap();
    assert!(
        selected
            .metrics
            .iter()
            .all(|m| m.reason == InputReason::None)
    );
    assert!(select_baseline_features(selected.clone(), &FeatureSchema::b1(), &c).is_ok());
    assert_eq!(
        select_baseline_features(selected, &FeatureSchema::c1(), &c).unwrap_err(),
        InputReason::SkewExceeded
    );
}
#[test]
fn quality_definition_duplicate_and_measured_zero_keep_distinct_meanings() {
    for (mode, want) in [
        (0, InputReason::SourceLimited),
        (1, InputReason::WrongDefinition),
        (2, InputReason::WrongDefinition),
        (3, InputReason::OutOfRange),
        (4, InputReason::None),
    ] {
        let (mut i, c) = fixture();
        let f = &mut Arc::make_mut(&mut Arc::make_mut(&mut i).evidence.as_mut().unwrap().snapshot)
            .executed_flow;
        match mode {
            0 => f.quality.source_limited = true,
            1 => f.definition_version = "other-definition".into(),
            2 => f.metrics.push(f.metrics[0].clone()),
            3 => f.metrics[0].value = Some(2.),
            _ => f.metrics[0].value = Some(0.),
        }
        let s = admit_analysis_inputs(i, &c).unwrap();
        assert_eq!(s.metrics[4].reason, want);
        if mode == 4 {
            assert_eq!(s.metrics[4].value, Some(0.));
        } else {
            assert!(s.metrics[4].value.is_none());
        }
    }
}
#[test]
fn budget_counts_retained_unselected_families_and_never_reduces_settings() {
    let (mut i, mut c) = fixture();
    let before = i.requested_owned_bytes().unwrap();
    let extra = &mut Arc::make_mut(&mut Arc::make_mut(&mut i).evidence.as_mut().unwrap().snapshot)
        .derivatives
        .limitation;
    extra.reserve_exact(100000);
    assert!(i.requested_owned_bytes().unwrap() >= before + 100000);
    c.available_bytes = 100000;
    assert_eq!(
        admit_analysis_inputs(i, &c).unwrap_err(),
        InputReason::Capacity
    );
}
