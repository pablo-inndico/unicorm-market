//! New native producer/consumer regressions. Artificial-clock evidence only.
use super::*;
#[path = "../book_analysis/learning/repair_fixture_spec.rs"]
mod fixture;
use fixture::*;
use v2_market_analysis::{ForwardEvaluator, admit_analysis_inputs, select_baseline_features};
#[test]
fn c1_repair_native_independent_windows_survive_raw_reseeds_with_sampled_provenance() {
    let mut w = World::new();
    for i in 0..=24 {
        w.tick(i, true);
    }
    let p = w
        .reader
        .read(&w.s, START + 120_000_000)
        .unwrap()
        .input
        .context
        .clone()
        .unwrap();
    let cert = p
        .sampled
        .as_ref()
        .expect("owner must publish a typed sampled-series certificate");
    assert!(Arc::ptr_eq(&cert.settings, &w.s));
    assert!(Arc::ptr_eq(&cert.context, &p.snapshot));
    assert!(cert.fast.contributions_observed);
    assert_eq!(cert.raw_transitions, 2);
    assert_eq!(
        p.source.as_ref().unwrap().current.route,
        SAMPLED_CONTEXT_ROUTE_V2
    );
    assert_eq!(p.source.as_ref().unwrap().current.generation, 1);
    let f = admit_analysis_inputs(
        w.reader.read(&w.s, START + 120_000_000).unwrap().input,
        &w.reader.read(&w.s, START + 120_000_000).unwrap().context,
    )
    .unwrap();
    assert_eq!(f.metrics[2].reason, InputReason::None);
    assert_eq!(f.metrics[3].reason, InputReason::Warming);
}
#[test]
fn c1_repair_native_missing_publication_cannot_certify_an_unobserved_return() {
    let mut w = World::new();
    for i in 0..=26 {
        w.tick(i, i != 10);
    }
    let p = w
        .reader
        .read(&w.s, START + 130_000_000)
        .unwrap()
        .input
        .context
        .clone()
        .unwrap();
    assert!(!p.sampled.as_ref().unwrap().fast.contributions_observed);
    for i in 27..=40 {
        w.tick(i, true);
    }
    let p = w
        .reader
        .read(&w.s, START + 200_000_000)
        .unwrap()
        .input
        .context
        .clone()
        .unwrap();
    assert!(p.sampled.as_ref().unwrap().fast.contributions_observed);
    assert!(!p.sampled.as_ref().unwrap().slow.contributions_observed);
}
#[test]
fn c1_repair_native_pair_is_two_frame_scope_without_promoting_rolling_warmup() {
    let mut w = World::new();
    for i in 0..=3 {
        w.tick(i, true);
    }
    let r = w.reader.read(&w.s, START + 15_000_000).unwrap();
    assert!(
        !r.input
            .evidence
            .as_ref()
            .unwrap()
            .snapshot
            .liquidity
            .quality
            .warmup_complete
    );
    let f = admit_analysis_inputs(r.input, &r.context).unwrap();
    assert_eq!(f.metrics[5].reason, InputReason::None);
    assert_eq!(f.metrics[5].scope.unwrap().window_us, 0);
    assert!(f.metrics[5].scope.unwrap().previous_sequence.is_some());
    assert_eq!(
        w.stage.snapshot().liquidity.authority,
        EvidenceAuthority::Warming
    );
}
#[test]
fn c1_repair_native_c1_origins_mature_after_h_without_resetting_for_raw_reseeds() {
    let mut w = World::new();
    let end = START + 8_000_000_000;
    let plan = ForwardEvaluationPlan {
        schema_version: FORWARD_EVALUATION_SCHEMA_VERSION,
        settings: w.s.clone(),
        fit: EvaluationWindow {
            start_us: START,
            end_us: end,
        },
        calibration: EvaluationWindow {
            start_us: end,
            end_us: end + 1,
        },
        test: EvaluationWindow {
            start_us: end + 1,
            end_us: end + 2,
        },
        max_rows: 8,
        available_bytes: 16 * 1024 * 1024,
    };
    let mut eval = ForwardEvaluator::new(plan).unwrap();
    let mut registered = None;
    let mut eligible = 0;
    for i in 0..=800 {
        let at = w.tick(i, true);
        let r = w.reader.read(&w.s, at).unwrap();
        eval.observe(r.input.clone(), &r.context).unwrap();
        let f = admit_analysis_inputs(r.input, &r.context).unwrap();
        if select_baseline_features(f, &FeatureSchema::c1(), &r.context).is_ok() {
            eligible += 1;
            if registered.is_none() {
                registered = Some(eval.register_origin(None).unwrap());
            }
        }
    }
    assert!(
        eligible > 0,
        "genuine native calculations must reach the closed six-field selector"
    );
    let row = &eval.rows()[registered.unwrap()];
    assert!(
        matches!(row.state, EvaluationLabelState::Matured(_)),
        "C1-qualified native origin must mature at H"
    );
    assert_eq!(
        row.deadline_us - row.origin_us,
        w.s.candidate().operation_horizon_us
    );
    assert!(row.endpoint.unwrap().observed_at_us <= row.deadline_us);
}
#[test]
fn c1_repair_native_known_reference_gap_excludes_pending_results() {
    let mut w = World::new();
    let at = w.tick(0, true);
    let plan = ForwardEvaluationPlan {
        schema_version: FORWARD_EVALUATION_SCHEMA_VERSION,
        settings: w.s.clone(),
        fit: EvaluationWindow {
            start_us: START,
            end_us: START + 2_000_000_000,
        },
        calibration: EvaluationWindow {
            start_us: START + 2_000_000_000,
            end_us: START + 2_000_000_001,
        },
        test: EvaluationWindow {
            start_us: START + 2_000_000_001,
            end_us: START + 2_000_000_002,
        },
        max_rows: 8,
        available_bytes: 16 * 1024 * 1024,
    };
    let mut eval = ForwardEvaluator::new(plan).unwrap();
    let r = w.reader.read(&w.s, at).unwrap();
    eval.observe(r.input, &r.context).unwrap();
    let id = eval.register_origin(None).unwrap();
    // An actual missed cadence, unlike a normal raw-book reconstruction.
    let next = w.tick(2, true);
    let r = w.reader.read(&w.s, next).unwrap();
    assert!(eval.observe(r.input, &r.context).is_err());
    assert!(matches!(
        eval.rows()[id].state,
        EvaluationLabelState::Excluded(_)
    ));
}
#[test]
fn c1_repair_native_raw_family_loss_does_not_erase_observed_context_publications() {
    let mut w = World::new();
    for i in 0..=30 {
        w.tick(i, true);
    }
    let at = START + 151_000_000;
    w.stage.observe_loss(at, 1);
    let revoked = w.reader.revoke();
    drop(revoked);
    // The tick that first observes a new loss fails closed (generation integrity).
    let loss_tick = w.tick(31, true);
    assert!(w.reader.read(&w.s, loss_tick).is_none());
    let now = w.tick(32, true);
    let r = w
        .reader
        .read(&w.s, now)
        .expect("sampled context remains independently readable during raw-family warmup");
    let s = admit_analysis_inputs(r.input, &r.context).unwrap();
    assert_eq!(s.reference_reason, InputReason::None);
    assert_ne!(s.metrics[4].reason, InputReason::None);
}
#[test]
fn c1_repair_native_pair_requires_supported_rank_on_its_actual_predecessor() {
    let mut w = World::new();
    w.market.bids = Arc::from(w.market.bids[..800].to_vec());
    w.market.exact_bids = Arc::from(w.market.exact_bids[..800].to_vec());
    w.market.retained_bid_levels = 800;
    w.tick(0, true);
    w.tick(1, true);
    w.market = market();
    let at = w.tick(2, true);
    let r = w.reader.read(&w.s, at).unwrap();
    let f = admit_analysis_inputs(r.input, &r.context).unwrap();
    assert_ne!(
        f.metrics[5].reason,
        InputReason::None,
        "current rank cannot hide an undersupported predecessor"
    );
    let at = w.tick(3, true);
    let r = w.reader.read(&w.s, at).unwrap();
    let f = admit_analysis_inputs(r.input, &r.context).unwrap();
    assert_eq!(f.metrics[5].reason, InputReason::None);
}
