mod common;
use common::*;
use v2_analysis_contracts::*;
use v2_market_analysis::*;
#[test]
fn a_training_worker_paused_beyond_the_decision_cadence_cannot_seal_old_inputs_as_new() {
    let s = settings();
    let mut rows = AdaptiveRows::new(s.clone()).unwrap();
    let start = 4_000_000_000;
    let cadence = s.operation_profile().policy.decision_cadence_us;
    for k in 0..520 {
        let (i, c) = frame(&s, start + k * cadence, k + 20, 10000., 1);
        rows.observe(i, &c).unwrap();
    }
    assert!(matches!(
        rows.train(1, || start + 520 * cadence + 1),
        Err(InputReason::Stale)
    ));
}
