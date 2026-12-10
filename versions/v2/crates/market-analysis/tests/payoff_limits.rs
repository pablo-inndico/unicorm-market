#[path = "payoff_common/mod.rs"]
mod contract;
use std::sync::Arc;
use v2_analysis_contracts::*;

#[test]
fn first_passage_counterexamples_share_endpoint_and_extremes_without_sharing_order() {
    let paths = [[0., 20., -10., 2.], [0., -10., 20., 2.], [0., 1., -1., 2.]];
    let first: Vec<_> = paths
        .iter()
        .map(|p| {
            p.iter()
                .position(|x| *x >= 20. || *x <= -10.)
                .map(|k| if p[k] >= 20. { "TARGET" } else { "STOP" })
                .unwrap_or("TIMEOUT")
        })
        .collect();
    assert_eq!(first, ["TARGET", "STOP", "TIMEOUT"]);
    assert!(paths.iter().all(|p| p[3] == 2.));
    assert_eq!(
        paths[0].iter().copied().reduce(f64::max),
        paths[1].iter().copied().reduce(f64::max)
    );
    assert_eq!(
        paths[0].iter().copied().reduce(f64::min),
        paths[1].iter().copied().reduce(f64::min)
    );
    // Witnesses illustrate missing information only; no production path labeler is added.
    let (o, m, v, c) = contract::terminal();
    let i = Arc::new(
        BarrierIntent::from_request(contract::request(v.selection.input.clone()), &c).unwrap(),
    );
    let p = PayoffAuthoritySnapshot::assess(Some(&i), Some(&o), Some(&m), Some(&v), &c).unwrap();
    assert_eq!(p.gates().path, PayoffBlocker::TerminalRangeOnly);
    assert_eq!(p.gates().payoff, PayoffBlocker::MissingExecutablePayoff);
}
#[test]
fn deadline_overflow_and_causal_reference_mutations_are_not_repaired() {
    let (input, mut c) = contract::inputs::fixture();
    let mut future = (*contract::request(input.clone())).clone();
    Arc::make_mut(&mut future.input).assessed_at_us = u64::MAX - 1;
    future.expires_at_us = u64::MAX;
    c.as_of_us = u64::MAX - 1;
    assert_eq!(
        BarrierIntent::from_request(Arc::new(future), &c).unwrap_err(),
        InputReason::OutOfRange
    );
    let (input, c) = contract::inputs::fixture();
    let mut wrong = (*contract::request(input)).clone();
    let publication = Arc::make_mut(&mut wrong.input).context.as_mut().unwrap();
    Arc::make_mut(publication.source.as_mut().unwrap()).published_at_us += 1;
    assert_eq!(
        BarrierIntent::from_request(Arc::new(wrong), &c).unwrap_err(),
        InputReason::FutureInput
    );
}
#[test]
fn intent_terminal_input_origin_cannot_be_substituted_even_with_equal_values() {
    let (o, m, v, c) = contract::terminal();
    let copy = Arc::new((*v.selection.input).clone());
    let i = Arc::new(BarrierIntent::from_request(contract::request(copy), &c).unwrap());
    assert_eq!(
        PayoffAuthoritySnapshot::assess(Some(&i), Some(&o), Some(&m), Some(&v), &c).unwrap_err(),
        InputReason::MissingProvenance
    );
}
