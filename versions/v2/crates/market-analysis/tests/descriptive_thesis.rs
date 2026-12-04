#[path = "../../../fixtures/baseline-input.rs"]
mod inputs;
use std::sync::Arc;
use std::time::Instant;
use v2_analysis_contracts::*;
use v2_market_analysis::*;

fn fixture(book: f64, flow: f64) -> (Arc<AnalysisInputView>, AnalysisReadContext) {
    let (mut input, c) = inputs::fixture();
    let n = Arc::make_mut(&mut input);
    Arc::make_mut(&mut n.context.as_mut().unwrap().snapshot)
        .fast
        .depth_imbalance = Some(book);
    Arc::make_mut(&mut n.evidence.as_mut().unwrap().snapshot)
        .executed_flow
        .metrics[0]
        .value = Some(flow);
    (input, c)
}

#[test]
fn nine_sign_pairs_describe_agreement_conflict_and_measured_zero_without_votes() {
    for (book, flow, joint) in [
        (1., 1., ThesisAgreement::BidHeavyWithBuys),
        (-1., -1., ThesisAgreement::AskHeavyWithSells),
        (1., -1., ThesisAgreement::Conflict),
        (-1., 1., ThesisAgreement::Conflict),
        (0., 0., ThesisAgreement::NoJointDirection),
        (0., 1., ThesisAgreement::NoJointDirection),
        (0., -1., ThesisAgreement::NoJointDirection),
        (1., 0., ThesisAgreement::NoJointDirection),
        (-1., 0., ThesisAgreement::NoJointDirection),
    ] {
        let (input, c) = fixture(book, flow);
        let result = describe_thesis(input.clone(), &c).unwrap();
        assert_eq!(result.agreement, joint);
        let sign = |x: f64| {
            if x > 0. {
                ThesisSign::Positive
            } else if x < 0. {
                ThesisSign::Negative
            } else {
                ThesisSign::Zero
            }
        };
        assert_eq!(result.book_sign, Some(sign(book)));
        assert_eq!(result.flow_sign, Some(sign(flow)));
        assert_eq!(result.state, AnalysisState::Advisory);
        assert!(Arc::ptr_eq(&result.settings, &c.settings));
        assert!(Arc::ptr_eq(&result.selection.input, &input));
        let role = match joint {
            ThesisAgreement::Conflict => ThesisRelation::Conflicting,
            ThesisAgreement::NoJointDirection => ThesisRelation::NonDirectional,
            _ => ThesisRelation::Supporting,
        };
        for id in [
            BaselineMetric::DepthImbalance,
            BaselineMetric::ExecutedImbalance,
        ] {
            assert_eq!(result.evidence[id as usize].relation, role);
        }
        for id in [
            BaselineMetric::Spread,
            BaselineMetric::FastVolatility,
            BaselineMetric::SlowVolatility,
            BaselineMetric::LiquidityPairChange,
        ] {
            assert_eq!(
                result.evidence[id as usize].relation,
                ThesisRelation::Context
            );
        }
        validate_descriptive_thesis(&result, &input, &c).unwrap();
    }
}

#[test]
fn absence_is_not_zero_and_independent_context_survives_partial_evidence() {
    let (mut input, c) = fixture(0., 0.);
    Arc::make_mut(&mut input).evidence = None;
    let r = describe_thesis(input.clone(), &c).unwrap();
    assert_eq!(r.book_sign, Some(ThesisSign::Zero));
    assert_eq!(r.flow_sign, None);
    assert_eq!(r.agreement, ThesisAgreement::Unavailable);
    assert_eq!(r.evidence[1].relation, ThesisRelation::Independent);
    assert_eq!(r.evidence[4].reason, InputReason::MissingInput);
    assert_eq!(r.evidence[4].expires_at_us, None);
    assert_eq!(r.selection.metrics[3].value, Some(3.));
    assert_eq!(r.state, AnalysisState::Advisory);
    Arc::make_mut(&mut input).context = None;
    let absent = describe_thesis(input, &c).unwrap();
    assert_eq!(absent.state, AnalysisState::Unavailable);
    assert_eq!(absent.book_sign, None);
    assert!(
        absent
            .evidence
            .iter()
            .all(|e| e.relation == ThesisRelation::Unavailable)
    );
}

#[test]
fn transient_fast_reversal_does_not_rewrite_slow_context_or_add_book_votes() {
    let (mut input, c) = fixture(0.4, 0.5);
    let before = describe_thesis(input.clone(), &c).unwrap();
    let slow = input.context.as_ref().unwrap().snapshot.slow;
    Arc::make_mut(&mut Arc::make_mut(&mut input).context.as_mut().unwrap().snapshot)
        .fast
        .depth_imbalance = Some(-0.4);
    let after = describe_thesis(input, &c).unwrap();
    assert_eq!(before.agreement, ThesisAgreement::BidHeavyWithBuys);
    assert_eq!(after.agreement, ThesisAgreement::Conflict);
    assert_eq!(
        after
            .selection
            .input
            .context
            .as_ref()
            .unwrap()
            .snapshot
            .slow,
        slow
    );
    assert_eq!(
        after.selection.metrics[3].value,
        before.selection.metrics[3].value
    );
    assert_eq!(
        after
            .evidence
            .iter()
            .filter(|e| e.relation == ThesisRelation::Conflicting)
            .count(),
        2
    );
    assert_eq!(after.selection.metrics[5].value, Some(42.));
    assert_eq!(before.selection.metrics[1].value, Some(0.4));
}

#[test]
fn missing_or_invalid_context_is_named_without_erasing_valid_book_and_flow() {
    let (mut input, c) = fixture(0.4, 0.5);
    let n = Arc::make_mut(&mut input);
    Arc::make_mut(&mut n.context.as_mut().unwrap().snapshot)
        .slow
        .ready = false;
    Arc::make_mut(&mut n.evidence.as_mut().unwrap().snapshot)
        .liquidity
        .quality
        .sequence_continuous = false;
    let r = describe_thesis(input.clone(), &c).unwrap();
    assert_eq!(r.agreement, ThesisAgreement::BidHeavyWithBuys);
    assert_eq!(r.evidence[3].reason, InputReason::Warming);
    assert_eq!(r.evidence[5].reason, InputReason::Discontinuous);
    assert_eq!(r.evidence[5].relation, ThesisRelation::Unavailable);
    Arc::make_mut(
        &mut Arc::make_mut(&mut input)
            .evidence
            .as_mut()
            .unwrap()
            .snapshot,
    )
    .executed_flow
    .metrics[0]
        .value = Some(f64::NAN);
    let bad = describe_thesis(input, &c).unwrap();
    assert_eq!(bad.agreement, ThesisAgreement::Unavailable);
    assert_eq!(bad.evidence[4].reason, InputReason::NonFinite);
    assert_eq!(bad.evidence[1].relation, ThesisRelation::Independent);
}

#[test]
fn prior_thesis_is_invalidated_by_time_settings_horizon_or_source_authority() {
    let (input, c) = fixture(0.4, 0.5);
    let r = describe_thesis(input.clone(), &c).unwrap();
    for case in 0..7 {
        let mut changed = c.clone();
        let mut output = r.clone();
        let reason = match case {
            0 => {
                changed.settings = Arc::new((*c.settings).clone());
                InputReason::ForeignSettings
            }
            1 => {
                output.horizon_us += 1;
                InputReason::WrongHorizon
            }
            2 => {
                changed.as_of_us = r.assessed_at_us - 1;
                InputReason::FutureInput
            }
            3 => {
                changed.as_of_us = r.expires_at_us + 1;
                InputReason::Stale
            }
            4 => {
                changed.sources[1].generation += 1;
                InputReason::GenerationChanged
            }
            5 => {
                changed.sources[1].valid = false;
                InputReason::WrongSource
            }
            _ => {
                changed.sources[1].sequence += 1;
                InputReason::OutOfOrder
            }
        };
        assert_eq!(
            validate_descriptive_thesis(&output, &input, &changed)
                .unwrap_err()
                .reason,
            reason,
            "case {case}"
        );
    }
    assert_eq!(r.agreement, ThesisAgreement::BidHeavyWithBuys);
}

#[test]
fn exact_request_mapping_and_native_scope_are_guarded_against_substitution() {
    let (input, c) = fixture(0.4, 0.5);
    let r = describe_thesis(input.clone(), &c).unwrap();
    let foreign = Arc::new((*input).clone());
    assert_eq!(
        validate_descriptive_thesis(&r, &foreign, &c)
            .unwrap_err()
            .reason,
        InputReason::MissingProvenance
    );
    for case in 0..3 {
        let mut bad = r.clone();
        match case {
            0 => bad.agreement = ThesisAgreement::Conflict,
            1 => bad.evidence[5].relation = ThesisRelation::Supporting,
            _ => {
                Arc::make_mut(&mut bad.selection).metrics[1]
                    .scope
                    .as_mut()
                    .unwrap()
                    .window_us = 1
            }
        }
        assert_eq!(
            validate_descriptive_thesis(&bad, &input, &c)
                .unwrap_err()
                .reason,
            InputReason::WrongDefinition
        );
    }
}

#[test]
fn expiry_and_requested_ownership_use_the_full_shared_settings_budget() {
    let (input, mut c) = fixture(0.4, 0.5);
    let r = describe_thesis(input.clone(), &c).unwrap();
    let policy_end = c.as_of_us + c.settings.operation_profile().policy.profile_expiry_us;
    let mut end = policy_end;
    for (id, item) in BASELINE_METRICS.into_iter().zip(&r.evidence) {
        let budget = if (id as usize) < 4 {
            c.settings.candidate().stale_after_us
        } else {
            c.settings.candidate().futures_freshness_us
        };
        assert_eq!(
            item.expires_at_us,
            Some(policy_end.min(inputs::NOW + budget))
        );
        end = end.min(item.expires_at_us.unwrap());
    }
    assert_eq!(r.expires_at_us, end);
    c.available_bytes = r.requested_bytes - 1;
    assert_eq!(
        describe_thesis(input.clone(), &c).unwrap_err(),
        InputReason::Capacity
    );
    c.available_bytes = r.requested_bytes;
    describe_thesis(input, &c).unwrap();
}

#[test]
fn construction_and_reuse_share_exact_current_watermark_qualification() {
    let (input, mut c) = fixture(0.4, 0.5);
    let old = describe_thesis(input.clone(), &c).unwrap();
    c.sources[1].sequence += 1;
    let fresh = describe_thesis(input.clone(), &c).unwrap();
    assert_eq!(fresh.agreement, ThesisAgreement::Unavailable);
    assert_eq!(fresh.flow_sign, None);
    assert_eq!(fresh.evidence[4].reason, InputReason::OutOfOrder);
    assert_eq!(fresh.evidence[1].relation, ThesisRelation::Independent);
    validate_descriptive_thesis(&fresh, &input, &c).unwrap();
    let invalid = validate_descriptive_thesis(&old, &input, &c).unwrap_err();
    assert_eq!(invalid.metric, Some(BaselineMetric::ExecutedImbalance));
    assert_eq!(invalid.reason, InputReason::OutOfOrder);
    assert_eq!(old.agreement, ThesisAgreement::BidHeavyWithBuys);
}

#[test]
fn descriptive_assessment_is_bounded_without_retaining_turn_history() {
    let (input, c) = fixture(0.4, 0.5);
    let count = Arc::strong_count(&input);
    let mut elapsed = Vec::with_capacity(2000);
    let start = Instant::now();
    let mut bytes = 0;
    for _ in 0..2000 {
        let tick = Instant::now();
        let r = describe_thesis(input.clone(), &c).unwrap();
        assert_eq!(r.agreement, ThesisAgreement::BidHeavyWithBuys);
        bytes = r.requested_bytes;
        elapsed.push(tick.elapsed().as_micros());
    }
    assert_eq!(Arc::strong_count(&input), count);
    elapsed.sort_unstable();
    eprintln!(
        "THESIS samples=2000 p50_us={} p95_us={} p99_us={} max_us={} requested_bytes={} wall_us={}",
        elapsed[999],
        elapsed[1899],
        elapsed[1979],
        elapsed[1999],
        bytes,
        start.elapsed().as_micros()
    );
    assert!(start.elapsed().as_secs() < 20);
    assert!(elapsed[1899] < 5000 && elapsed[1979] < 10000);
}
